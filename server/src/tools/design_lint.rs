//! design_lint —— 把"审美"里**机器能判定的部分**做成通过/失败门。
//!
//! 立论：模型自评擅长层级与节奏，不擅长精确数值；数值交给确定性工具，
//! 模型只负责"为什么这样更好"。两者配合才是可复现的设计回路（见 SP-DESIGN）。
//! 纯文本扫描，不依赖浏览器/截图，因此快、离线、可进 CI。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::mcp::registry::BuiltinTool;

const SRC_EXT: &[&str] = &[
    "css", "scss", "less", "sass", "html", "htm", "tsx", "jsx", "vue", "svelte", "js", "ts",
];
/// 4/8 阶梯（含常用的 2/6/10/12/20/28 等半档）。13px、27px 这类任意值一律报。
const SPACING_SCALE: &[i32] = &[
    0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 120, 128, 160, 192, 256,
];
const MAX_FILES: usize = 200;
const MAX_FILE_BYTES: u64 = 1_000_000;

static RE_SPACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(margin|padding|gap|row-gap|column-gap|top|left|right|bottom|inset)\s*[:=]\s*([^;{}]+)").unwrap()
});
static RE_PX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(-?\d+(?:\.\d+)?)px").unwrap());
static RE_HEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3})\b").unwrap());
static RE_COLOR_DECL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)color\s*:\s*(#[0-9a-fA-F]{3,8})\b").unwrap());
static RE_BG_DECL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)background(?:-color)?\s*:\s*(#[0-9a-fA-F]{3,8})\b").unwrap());
static RE_OUTLINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)outline\s*:\s*(none|0)\b").unwrap());
static RE_TRANS_ALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)transition\s*:\s*all\b").unwrap());
static RE_DURATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+(?:\.\d+)?)(ms|s)\b").unwrap());
static RE_FONT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)font-size\s*:\s*(\d+(?:\.\d+)?)(px|rem|em)\b").unwrap());
static RE_LOREM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)lorem\s+ipsum").unwrap());
static RE_TAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(min-height|height|width)\s*:\s*(\d+)px").unwrap());

#[derive(Debug, Clone)]
pub struct Finding {
    pub severity: &'static str,
    pub rule: &'static str,
    pub file: String,
    pub line: usize,
    pub found: String,
    pub fix: String,
}

fn push(out: &mut Vec<Finding>, severity: &'static str, rule: &'static str,
        file: &Path, line: usize, found: impl Into<String>, fix: impl Into<String>) {
    out.push(Finding {
        severity, rule,
        file: file.to_string_lossy().to_string(),
        line,
        found: found.into(),
        fix: fix.into(),
    });
}

fn is_token_file(p: &Path) -> bool {
    let n = p.file_name().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
    ["token", "theme", "variable", "palette", "color"].iter().any(|k| n.contains(k))
}

fn collect_files(path: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_FILES {
        return;
    }
    if path.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    let Ok(rd) = std::fs::read_dir(path) else { return; };
    for e in rd.flatten() {
        if out.len() >= MAX_FILES {
            break;
        }
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_lowercase();
        if p.is_dir() {
            if matches!(name.as_str(), "node_modules" | "target" | ".git" | "dist" | "build" | "coverage" | ".next") {
                continue;
            }
            collect_files(&p, out);
        } else {
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
            if SRC_EXT.contains(&ext.as_str()) {
                out.push(p);
            }
        }
    }
}

/// WCAG 相对亮度与对比度（只处理 #rgb / #rrggbb / #rrggbbaa）。
pub fn contrast_ratio(fg: &str, bg: &str) -> Option<f64> {
    fn rgb(hex: &str) -> Option<[f64; 3]> {
        let h = hex.trim_start_matches('#');
        let full = match h.len() {
            3 => h.chars().map(|c| format!("{c}{c}")).collect::<String>(),
            6 | 8 => h[..6].to_string(),
            _ => return None,
        };
        let v = u32::from_str_radix(&full, 16).ok()?;
        Some([
            ((v >> 16) & 0xff) as f64 / 255.0,
            ((v >> 8) & 0xff) as f64 / 255.0,
            (v & 0xff) as f64 / 255.0,
        ])
    }
    fn lum(c: [f64; 3]) -> f64 {
        let f = |x: f64| if x <= 0.039_28 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    }
    let (a, b) = (lum(rgb(fg)?), lum(rgb(bg)?));
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    Some((hi + 0.05) / (lo + 0.05))
}

/// 扫描单文件（纯函数，便于单测）。`font_sizes` 跨文件共享，用于字阶档数检查。
pub fn lint_text(src: &str, path: &Path, font_sizes: &mut HashSet<String>) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut last_bg: Option<String> = None;
    let mut selector = String::new();

    for (idx, raw) in src.lines().enumerate() {
        let line = idx + 1;
        let t = raw.trim();
        if t.is_empty() || t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
            continue;
        }
        // CSS 块边界：进入新块时清掉上一个块的背景色，避免跨块误判对比度。
        // 注意单行块 `button { height: 30px; }` 同时含 { 和 } —— 选择器要留到本行检查完再清，
        // 否则按钮的 tap-target 检查会永远看不到选择器（历史 bug：单行 CSS 被整块跳过）。
        let closes = t.contains('}');
        if t.contains('{') {
            selector = t.split('{').next().unwrap_or("").to_lowercase();
            last_bg = None;
        }
        if let Some(c) = RE_BG_DECL.captures(t).and_then(|c| c.get(1)) {
            last_bg = Some(c.as_str().to_string());
        }

        // ① 间距阶梯
        for cap in RE_SPACE.captures_iter(t) {
            let prop = cap.get(1).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
            let val = cap.get(2).map(|m| m.as_str()).unwrap_or("");
            for m in RE_PX.captures_iter(val) {
                let px = m.get(1).and_then(|x| x.as_str().parse::<f64>().ok()).unwrap_or(0.0);
                let rounded = px.round() as i32;
                if px.fract() != 0.0 || !SPACING_SCALE.contains(&rounded) {
                    let k = format!("space:{line}:{prop}:{rounded}");
                    if seen.insert(k) {
                        push(&mut out, "important", "space-use-a-scale", path, line,
                             format!("{prop}: {}px", m.get(1).map(|x| x.as_str()).unwrap_or("?")),
                             "换成 4/8 阶梯值（…12 / 16 / 24 / 32…）；确需半档也要来自设计 token");
                    }
                }
            }
        }

        // ② 硬编码颜色（token 定义文件放行）
        if !is_token_file(path) {
            for m in RE_HEX.find_iter(t) {
                let k = format!("hex:{line}:{}", m.as_str());
                if seen.insert(k) {
                    push(&mut out, "polish", "color-use-tokens", path, line,
                         m.as_str().to_string(), "改成语义 token / CSS 变量（如 var(--color-surface)）");
                }
            }
        }

        // ③ 对比度（同一 CSS 块内 color 与 background 配对）
        // 对比度：`background-color:` 里也含 "color:"，先遮掉再取前景色，避免把背景当前景
        let color_line = t.replace("background-color", "bg-color");
        if let Some(fg) = RE_COLOR_DECL.captures(&color_line).and_then(|c| c.get(1)) {
            if let Some(bg) = &last_bg {
                if let Some(ratio) = contrast_ratio(fg.as_str(), bg) {
                    if ratio < 4.5 {
                        let k = format!("contrast:{line}");
                        if seen.insert(k) {
                            push(&mut out, "blocking", "color-meet-contrast", path, line,
                                 format!("{} on {bg} = {ratio:.2}:1", fg.as_str()),
                                 "正文至少 4.5:1（大字/图标 3:1）；加深文字或换背景色，别靠降低不透明度");
                        }
                    }
                }
            }
        }

        // ④ 焦点可见性
        if RE_OUTLINE.is_match(t) && !t.contains("focus-visible") {
            let focus_near = src.lines().skip(idx.saturating_sub(2)).take(5).any(|l| l.contains("focus-visible"));
            if !focus_near {
                push(&mut out, "blocking", "state-focus-visible", path, line,
                     "outline: none 且附近没有 :focus-visible 替代",
                     "删掉 outline:none，或用 :focus-visible 给一个可见的 focus ring");
            }
        }

        // ⑤ 动效：transition: all / 时长过长
        if RE_TRANS_ALL.is_match(t) {
            push(&mut out, "polish", "motion-transform-opacity-only", path, line,
                 "transition: all", "只过渡 transform / opacity 等具体属性，避免全属性重排");
        }
        if t.contains("transition") || t.contains("animation") {
            for c in RE_DURATION.captures_iter(t) {
                let n = c.get(1).and_then(|x| x.as_str().parse::<f64>().ok()).unwrap_or(0.0);
                let ms = if c.get(2).map(|x| x.as_str()) == Some("s") { n * 1000.0 } else { n };
                if ms > 300.0 {
                    let k = format!("duration:{line}:{ms}");
                    if seen.insert(k) {
                        push(&mut out, "important", "motion-under-300ms", path, line,
                             format!("{ms:.0}ms"), "UI 过渡压到 150–250ms；入场类不超过 300ms");
                    }
                }
            }
        }

        // ⑥ 字阶收集（跨文件统计，见 lint_path）
        for c in RE_FONT.captures_iter(t) {
            if let Some(v) = c.get(1) {
                font_sizes.insert(format!("{}{}", v.as_str(), c.get(2).map(|x| x.as_str()).unwrap_or("")));
            }
        }

        // ⑦ 占位文案
        if RE_LOREM.is_match(t) {
            push(&mut out, "blocking", "content-realism", path, line,
                 "lorem ipsum", "换成真实长度的文案；假文案会藏住换行、溢出、层级问题");
        }

        // ⑧ 点击目标（只针对按钮类选择器）
        if ["button", "btn", "cta", "icon-button"].iter().any(|k| selector.contains(k)) {
            if let Some(c) = RE_TAP.captures(t) {
                let px = c.get(2).and_then(|x| x.as_str().parse::<i32>().ok()).unwrap_or(999);
                if px < 44 {
                    let k = format!("tap:{line}");
                    if seen.insert(k) {
                        push(&mut out, "important", "resp-touch-target-size", path, line,
                             format!("{}: {}px", c.get(1).map(|x| x.as_str()).unwrap_or("height"), px),
                             "可点区域至少 44×44；用 padding 撑开，别把图标本身放大");
                    }
                }
            }
        }

        // ⑨ !important
        if t.contains("!important") {
            push(&mut out, "polish", "avoid-important", path, line,
                 "!important", "多半是层叠顺序没理清；提高选择器特异性或改结构，别用 !important 盖");
        }
        if closes {
            selector.clear();
            last_bg = None;
        }
    }
    out
}

/// 扫描文件/目录，产出分级清单（机器判定部分）。
pub fn lint_path(target: &Path, max_findings: usize) -> Result<Value, String> {
    if !target.exists() {
        return Err(format!("[DESIGN_LINT_NOT_FOUND] 路径不存在：{}", target.display()));
    }
    let mut files = Vec::new();
    collect_files(target, &mut files);
    files.retain(|p| {
        std::fs::metadata(p).map(|m| m.len() <= MAX_FILE_BYTES).unwrap_or(false)
    });
    let mut all = Vec::new();
    let mut font_sizes: HashSet<String> = HashSet::new();
    for p in &files {
        match std::fs::read_to_string(p) {
            Ok(src) => all.extend(lint_text(&src, p, &mut font_sizes)),
            Err(_) => continue, // 非 UTF-8（图片冒充等）跳过，不阻塞整轮
        }
    }
    if font_sizes.len() > 7 {
        all.push(Finding {
            severity: "important",
            rule: "type-modular-scale",
            file: target.to_string_lossy().to_string(),
            line: 0,
            found: format!("发现 {} 种字号：{}", font_sizes.len(),
                font_sizes.iter().take(12).cloned().collect::<Vec<_>>().join(", ")),
            fix: "收敛到 5–7 档的模块字阶，相邻档比例 ≥1.2；不要每处随手写一个字号".to_string(),
        });
    }
    all.sort_by(|a, b| sev(a.severity).cmp(&sev(b.severity)).then(a.file.cmp(&b.file)).then(a.line.cmp(&b.line)));
    let counts = json!({
        "blocking": all.iter().filter(|f| f.severity == "blocking").count(),
        "important": all.iter().filter(|f| f.severity == "important").count(),
        "polish": all.iter().filter(|f| f.severity == "polish").count()
    });
    let verdict = if counts["blocking"].as_u64().unwrap_or(0) > 0 {
        "blocking"
    } else if counts["important"].as_u64().unwrap_or(0) > 0 {
        "needs_work"
    } else {
        "pass"
    };
    let cap = max_findings.clamp(1, 200);
    let shown: Vec<Value> = all.iter().take(cap).map(finding_json).collect();
    let top3: Vec<Value> = all.iter().take(3).map(finding_json).collect();
    Ok(json!({
        "target": target.to_string_lossy(),
        "files_scanned": files.len(),
        "verdict": verdict,
        "counts": counts,
        "rules_checked": ["space-use-a-scale", "color-use-tokens", "color-meet-contrast",
                          "state-focus-visible", "motion-transform-opacity-only", "motion-under-300ms",
                          "type-modular-scale", "content-realism", "resp-touch-target-size", "avoid-important"],
        "findings": shown,
        "top3": top3,
        "note": "这里只覆盖机器能算的部分。层级/节奏/对齐/克制必须由你按 SP-DESIGN rubric 逐条自评，不能拿本工具 pass 当设计通过。"
    }))
}

fn sev(s: &str) -> u8 {
    match s { "blocking" => 0, "important" => 1, _ => 2 }
}

fn finding_json(f: &Finding) -> Value {
    json!({"severity": f.severity, "rule": f.rule, "file": f.file,
           "line": f.line, "found": f.found, "fix": f.fix})
}

/// 完整 rubric 走工具按需取（真正的渐进披露）：注册进 specs 的只是短协议，
/// 1457 字的全文若常驻注入，会把同一轮命中的其它规范挤成摘要。
pub const DESIGN_RUBRIC: &str = include_str!("../../specs/rules/design_rubric.md");

pub struct DesignCritiqueTool;

#[async_trait::async_trait]
impl BuiltinTool for DesignCritiqueTool {
    fn name(&self) -> &'static str {
        "design_critique"
    }

    fn description(&self) -> &'static str {
        "取回**完整设计评审清单**：返回 Markdown 全文（10 条可判定 rubric + 具名反模式 + 四个练判断动作 + 交付回路 + 自评输出格式）。\
         做 UI / 排版 / 布局 / 样式任务时**第一步调它**；全文只在这一次工具回执里出现，不占常驻上下文。\
         拿到后逐条自评，输出 blocking / important / polish 三级清单；数值合规另跑 design_lint。"
    }

    fn input_schema(&self) -> Value {
        json!({"type": "object", "properties": {}})
    }

    fn annotations(&self) -> Value {
        json!({"read_only": true, "destructive": false, "idempotent": true})
    }

    async fn run(&self, _args: Value) -> Result<String, String> {
        Ok(DESIGN_RUBRIC.to_string())
    }
}

pub struct DesignLintTool;

#[async_trait::async_trait]
impl BuiltinTool for DesignLintTool {
    fn name(&self) -> &'static str {
        "design_lint"
    }

    fn description(&self) -> &'static str {
        "对样式/界面源码做**确定性设计检查**：间距是否落在 4/8 阶梯、字阶档数、硬编码颜色、\
         WCAG 对比度、焦点可见性、动效时长、点击目标、占位文案、!important。\
         返回 JSON：blocking / important / polish 三级清单，每条带 file:line、实际值与具体 fix，并给 top3。\
         **改完 UI 必须跑一次**，把 blocking 清零再交付；但 pass 只代表数值合规，\
         层级、节奏、留白、克制仍要按 SP-DESIGN rubric 人工自评。\
         path 可以是单个文件也可以是目录（自动跳过 node_modules/target/dist）。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "要检查的文件或目录的绝对路径"},
                "max_findings": {"type": "integer", "description": "最多返回多少条，默认 40，上限 200；按严重度排序后截断"}
            },
            "required": ["path"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": true, "destructive": false, "idempotent": true})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let raw = args.get("path").and_then(|v| v.as_str()).unwrap_or("").trim();
        if raw.is_empty() {
            return Err("[DESIGN_LINT_BAD_PATH] 必须给 path（文件或目录的绝对路径）".into());
        }
        let max = args.get("max_findings").and_then(|v| v.as_u64()).unwrap_or(40) as usize;
        lint_path(Path::new(raw), max).map(|v| v.to_string())
    }
}

#[cfg(test)]
#[path = "design_lint_tests.rs"]
mod design_lint_tests;
