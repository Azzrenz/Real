//! 项目认知卡（交接班）：**这个项目现在到哪一步**。
//!
//! 为什么单独一份，而不是塞进 `MEMORY.md` / `longterm/`：
//! - `MEMORY.md` 是**本任务**的笔记本，换个任务就看不到了；
//! - `longterm/project` 是静态事实（架构、入口），回答不了"进行到哪"；
//! - `progress.json` 是**这一轮在跑什么**（易失，只留 1 小时），不是项目进度。
//!
//! 这三者都答不上"我新开一个会话，这个项目现在处于什么阶段、下一步做什么"。
//! 本项目就回答这一句，别的不写。
//!
//! ## 谁写
//!
//! - `最近做完`：**代码写**。每轮收尾追加一行客观事实（日期 + 请求 + 改了几个文件 + commit）。
//!   不生成摘要：摘要会漂，事实不会。
//! - `现在到哪一步` / `接下来` / `规矩与坑`：**模型写**。这三项是语义判断，代码不代笔
//!   （自动摘要出来的"进展"比空着更糟——它会被当成事实继续传下去）。
//!
//! ## 放在哪
//!
//! `<工作区>/.real/cognition.md`。与 `progress.json` 同目录，属于 Real 自己的角落，
//! **不往用户源码树里塞文件**；但它跟着项目走 —— 换机器、换会话、换人都还在。

use std::path::{Path, PathBuf};

/// 与 `progress.json` 同一个目录（`.real/`）。
pub const REL_DIR: &str = ".real";
pub const REL_FILE: &str = "cognition.md";

/// 「最近做完」保留条数：多了就不是交接班，是流水账。
const RECENT_MAX: usize = 6;
/// 「接下来」保留条数。
const NEXT_MAX: usize = 4;
/// 「规矩与坑」保留条数。
const RULES_MAX: usize = 8;
/// 单行上限（字符）：一条能一口气读完。
const LINE_MAX: usize = 120;
/// 注入块总上限（字符）。它每轮都进上下文，贵在这里。
pub const INJECT_CHARS: usize = 1000;
const DONE_MAX: usize = 10;
const TRAP_MAX: usize = 10;
/// 注入时每段最多几条。
const INJECT_RECENT: usize = 2;
const INJECT_NEXT: usize = 2;
const INJECT_RULES: usize = 3;
const INJECT_DONE: usize = 2;
const INJECT_TRAP: usize = 2;

const H_STAGE: &str = "现在到哪一步";
const H_RECENT: &str = "最近做完";
const H_NEXT: &str = "接下来";
const H_RULES: &str = "规矩与坑";
const H_DONE: &str = "已经做好（别再重做）";
const H_TRAP: &str = "踩过的坑（别再试）";

fn skeleton() -> String {
    format!(
        "# 项目进度（交接班）\n\n\
         <!-- 给下一个会话看的：这个项目现在到哪一步。\n\
         `{H_RECENT}` 由 Real 每轮自动追加，不要手写；其余三段由模型在收尾时更新，人也可以直接改。 -->\n\n\
         ## {H_STAGE}\n\n（一句话：现在处于哪个阶段）\n\n\
         ## {H_RECENT}\n\n\
         ## {H_NEXT}\n\n（接下来要做的一两件事）\n\n\
         ## {H_RULES}\n\n（做这个项目不能违反的约束）\n\n\
         ## {H_DONE}\n\n（已经做好、以后别再动的，一行一条，≤10 条）\n\n\
         ## {H_TRAP}\n\n（踩过的坑、试过失败的做法，一行一条，≤10 条）\n"
    )
}

pub fn path_of(workspace: &str) -> PathBuf {
    Path::new(workspace).join(REL_DIR).join(REL_FILE)
}

/// 卡片存在就返回全文；不存在返回 None（不读盘、不报错）。
pub fn read(workspace: &str) -> Option<String> {
    let ws = workspace.trim();
    if ws.is_empty() {
        return None;
    }
    std::fs::read_to_string(path_of(ws)).ok()
}

/// 拆段：返回 (preamble, [(小标题, 正文行)])
fn split_sections(text: &str) -> (Vec<String>, Vec<(String, Vec<String>)>) {
    let mut pre: Vec<String> = Vec::new();
    let mut secs: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            secs.push((h.trim().to_string(), Vec::new()));
            continue;
        }
        match secs.last_mut() {
            Some((_, body)) => body.push(line.to_string()),
            None => pre.push(line.to_string()),
        }
    }
    (pre, secs)
}

/// 段体 → 有效条目（去掉空行与占位括号说明）。
fn items_of(body: &[String]) -> Vec<String> {
    body.iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .filter(|l| !(l.starts_with('（') && l.ends_with('）')))
        .map(|l| l.trim_start_matches(['-', '*', '·']).trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn sec<'a>(secs: &'a [(String, Vec<String>)], key: &str) -> Option<&'a Vec<String>> {
    secs.iter().find(|(h, _)| h.contains(key)).map(|(_, b)| b)
}

fn clip(s: &str, max: usize) -> String {
    let line: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut out: String = line.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// 每轮开局注入的紧凑块。文件不存在 / 全空 → 空串（不占上下文）。
pub fn render_for_prompt(workspace: &str, cap_chars: usize) -> String {
    let Some(text) = read(workspace) else {
        return String::new();
    };
    let (_, secs) = split_sections(&text);
    let stage = secs
        .iter()
        .find(|(h, _)| h.contains(H_STAGE))
        .and_then(|(_, b)| b.iter().map(|l| l.trim()).find(|l| !l.is_empty()))
        .map(|l| clip(l, LINE_MAX))
        .filter(|l| !l.starts_with('（'));
    let recent = sec(secs.as_slice(), H_RECENT).map(|b| items_of(b)).unwrap_or_default();
    let next = sec(secs.as_slice(), H_NEXT).map(|b| items_of(b)).unwrap_or_default();
    let rules = sec(secs.as_slice(), H_RULES).map(|b| items_of(b)).unwrap_or_default();

    let mut out = String::new();
    if let Some(s) = &stage {
        out.push_str(&format!("现在：{s}\n"));
    }
    let list = |label: &str, v: &[String], n: usize| -> String {
        if v.is_empty() {
            return String::new();
        }
        let mut s = format!("{label}\n");
        for it in v.iter().take(n) {
            s.push_str(&format!("- {}\n", clip(it, LINE_MAX)));
        }
        s
    };
    out.push_str(&list("最近做完", &recent, INJECT_RECENT));
    out.push_str(&list("接下来", &next, INJECT_NEXT));
    out.push_str(&list("规矩与坑", &rules, INJECT_RULES));
    // 这两段是抗稀释的：做好了别再动 / 踩过的坑别再试，永远跟着「现在」一起进上下文。
    let done = sec(secs.as_slice(), H_DONE).map(|b| items_of(b)).unwrap_or_default();
    let traps = sec(secs.as_slice(), H_TRAP).map(|b| items_of(b)).unwrap_or_default();
    out.push_str(&list("已经做好（别再重做）", &done, INJECT_DONE));
    out.push_str(&list("踩过的坑（别再试）", &traps, INJECT_TRAP));
    if out.trim().is_empty() {
        return String::new();
    }
    // 过期提醒只给一行：上下文里要的是"别当新地图用"，不是逐条播报。
    let stale = staleness(workspace);
    if !stale.is_empty() {
        let head = &stale[0];
        out.push_str(&format!(
            "⚠ {} 条可能过期（引用过的文件已{}）：{}（引用前先核对代码）\n",
            stale.len(),
            if head.reason == "missing" { "不存在" } else { "改动" },
            head.text
        ));
    }
    let body = format!(
        "【项目进度】{}\n{}\
         （要改就改这个文件：『现在到哪一步 / 接下来 / 规矩与坑』由你写，『最近做完』自动追加。）\n",
        path_of(workspace).display(),
        out
    );
    if body.chars().count() <= cap_chars {
        body
    } else {
        // 超预算就只留"现在"和一条"接下来"——进度卡的价值在判断，不在清单长度。
        let mut short = String::from("【项目进度】");
        if let Some(s) = &stage {
            short.push_str(&format!("\n现在：{s}"));
        }
        if let Some(n) = next.first() {
            short.push_str(&format!("\n接下来：{}", clip(n, LINE_MAX)));
        }
        short.push('\n');
        short
    }
}

/// 一轮收尾：把**客观事实**追加进「最近做完」。不生成任何语义摘要。
pub fn record_round(workspace: &str, request: &str, changed: usize, commit: Option<&str>) -> std::io::Result<()> {
    let ws = workspace.trim();
    if ws.is_empty() {
        return Ok(());
    }
    let dir = Path::new(ws).join(REL_DIR);
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(REL_FILE);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|_| skeleton());
    let (pre, mut secs) = split_sections(&text);

    let date = crate::agent::memory::journal::today();
    let time: String = chrono::Local::now().format("%H:%M").to_string();
    let req = clip(request, 42);
    let tail = match (changed, commit.filter(|c| !c.is_empty())) {
        (0, Some(c)) => format!("（commit {c}）"),
        (0, None) => String::new(),
        (n, Some(c)) => format!("（改 {n} 个文件，commit {c}）"),
        (n, None) => format!("（改 {n} 个文件）"),
    };
    let line = format!("- {date} {time} {req}{tail}");

    if secs.is_empty() {
        // 文件被人删成空 / 结构不成形：重建骨架后继续，别让"记一笔"失败。
        secs = split_sections(&skeleton()).1;
    }
    if !secs.iter().any(|(h, _)| h.contains(H_RECENT)) {
        secs.push((H_RECENT.to_string(), Vec::new()));
    }
    // 同一句请求连续出现（模型重跑 / 用户重发）不该刷屏
    let dup = secs
        .iter()
        .find(|(h, _)| h.contains(H_RECENT))
        .map(|(_, b)| items_of(b).iter().take(2).any(|l| *l == format!("{date} {time} {req}{tail}")))
        .unwrap_or(false);
    if !dup {
        if let Some((_, body)) = secs.iter_mut().find(|(h, _)| h.contains(H_RECENT)) {
            body.retain(|l| !l.trim().is_empty());
            body.insert(0, line);
            // 新的在前，只留最近 N 条
            let mut kept: Vec<String> = body
                .iter()
                .map(|l| l.trim_end().to_string())
                .filter(|l| !l.is_empty())
                .take(RECENT_MAX)
                .collect();
            kept.shrink_to_fit();
            *body = kept;
        }
    }
    trim_section(&mut secs, H_NEXT, NEXT_MAX);
    trim_section(&mut secs, H_RULES, RULES_MAX);
    trim_section(&mut secs, H_DONE, DONE_MAX);
    trim_section(&mut secs, H_TRAP, TRAP_MAX);

    // 段的标题之间只留一个空行：`pre` 里常带尾部空行，直接 join 会叠出两行。
    let mut out = pre.join("\n").trim_end().to_string();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    for (h, body) in secs {
        out.push_str(&format!("## {h}\n"));
        if !body.iter().any(|l| !l.trim().is_empty()) {
            out.push('\n');
            continue;
        }
        out.push('\n');
        for l in body {
            out.push_str(l.trim_end());
            out.push('\n');
        }
        out.push('\n');
    }
    atomic_write(&file, out.trim_end().to_string() + "\n")
}

// ── 对外接口（面板 / 设置 / 未来的 MCP 出口共用这一层） ─────────────────────
// 之前只有"提示词让模型去改 Markdown"这一条路：模型写错一点就整段覆盖，
// 面板也没法读。功能要成立，得有一个受控的读写面 —— 语义三段可改，
// 自动段只读，谁都不许把整份文件推倒重来。

/// 卡片视图。`recent` 是自动段：接口只读，写入口会忽略对它的修改。
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct View {
    pub path: String,
    pub exists: bool,
    pub stage: String,
    pub recent: Vec<String>,
    pub next: Vec<String>,
    pub rules: Vec<String>,
    pub done: Vec<String>,
    pub traps: Vec<String>,
}

/// 确保卡片存在（任何项目第一次被打开时就该有骨架，而不是等它跑完一轮）。
pub fn ensure(workspace: &str) -> std::io::Result<PathBuf> {
    let ws = workspace.trim();
    if ws.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "工作区为空，无法创建项目进度卡",
        ));
    }
    let dir = Path::new(ws).join(REL_DIR);
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(REL_FILE);
    if !file.exists() {
        atomic_write(&file, skeleton())?;
    }
    Ok(file)
}

pub fn view(workspace: &str) -> View {
    let path = path_of(workspace).display().to_string();
    let Some(text) = read(workspace) else {
        return View { path, exists: false, ..Default::default() };
    };
    let (_, secs) = split_sections(&text);
    let stage = secs
        .iter()
        .find(|(h, _)| h.contains(H_STAGE))
        .and_then(|(_, b)| b.iter().map(|l| l.trim()).find(|l| !l.is_empty()))
        .filter(|l| !(l.starts_with('（') && l.ends_with('）')))
        .map(|l| l.to_string())
        .unwrap_or_default();
    let list = |key: &str| sec(&secs, key).map(|b| items_of(b)).unwrap_or_default();
    View {
        path,
        exists: true,
        stage,
        recent: list(H_RECENT),
        next: list(H_NEXT),
        rules: list(H_RULES),
        done: list(H_DONE),
        traps: list(H_TRAP),
    }
}

/// 只改语义三段。`None` = 这段不动；空字符串/Vec = 清空。
/// 「最近做完」不在可写范围内 —— 它是事实记录，由 `record_round` 追加。
/// 兼容旧调用点的四段版入口（等价于 `update_all(.., None, None)`）；生产路径已改用 `update_all`，
/// 这里保留给测试与后续外部调用 —— 不要因为"没人用"删掉它。
#[allow(dead_code)]
pub fn update_sections(
    workspace: &str,
    stage: Option<&str>,
    next: Option<&[String]>,
    rules: Option<&[String]>,
) -> std::io::Result<()> {
    update_all(workspace, stage, next, rules, None, None)
}

/// 五段全量可写版（stage / next / rules / done / traps）。`None` = 该段不动。
pub fn update_all(
    workspace: &str,
    stage: Option<&str>,
    next: Option<&[String]>,
    rules: Option<&[String]>,
    done: Option<&[String]>,
    traps: Option<&[String]>,
) -> std::io::Result<()> {
    let file = ensure(workspace)?;
    let text = std::fs::read_to_string(&file).unwrap_or_else(|_| skeleton());
    let (pre, mut secs) = split_sections(&text);

    if let Some(s) = stage {
        let line = clip(s, LINE_MAX);
        if let Some((_, body)) = secs.iter_mut().find(|(h, _)| h.contains(H_STAGE)) {
            *body = if line.is_empty() { Vec::new() } else { vec![line] };
        } else {
            secs.push((H_STAGE.to_string(), vec![line]));
        }
    }
    let put_list = |secs: &mut Vec<(String, Vec<String>)>, key: &str, v: &[String], max: usize| {
        let body: Vec<String> = v
            .iter()
            .map(|l| clip(l, LINE_MAX))
            .filter(|l| !l.is_empty())
            .take(max)
            .map(|l| format!("- {l}"))
            .collect();
        if let Some((_, b)) = secs.iter_mut().find(|(h, _)| h.contains(key)) {
            *b = body;
        } else {
            secs.push((key.to_string(), body));
        }
    };
    if let Some(v) = next {
        put_list(&mut secs, H_NEXT, v, NEXT_MAX);
    }
    if let Some(v) = rules {
        put_list(&mut secs, H_RULES, v, RULES_MAX);
    }
    trim_section(&mut secs, H_NEXT, NEXT_MAX);
    trim_section(&mut secs, H_RULES, RULES_MAX);
    if let Some(v) = done {
        put_list(&mut secs, H_DONE, v, DONE_MAX);
    }
    if let Some(v) = traps {
        put_list(&mut secs, H_TRAP, v, TRAP_MAX);
    }
    trim_section(&mut secs, H_DONE, DONE_MAX);
    trim_section(&mut secs, H_TRAP, TRAP_MAX);

    // 段的标题之间只留一个空行：`pre` 里常带尾部空行，直接 join 会叠出两行。
    let mut out = pre.join("\n").trim_end().to_string();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    for (h, body) in secs {
        out.push_str(&format!("## {h}\n"));
        if !body.iter().any(|l| !l.trim().is_empty()) {
            out.push('\n');
            continue;
        }
        out.push('\n');
        for l in body {
            out.push_str(l.trim_end());
            out.push('\n');
        }
        out.push('\n');
    }
    atomic_write(&file, out.trim_end().to_string() + "\n")?;
    // 写完整理一次基线：新条目自动绑定它引用的文件，旧条目保持原有基线（不替用户"确认"）。
    let _ = refresh_baseline(workspace, false);
    Ok(())
}

fn trim_section(secs: &mut Vec<(String, Vec<String>)>, key: &str, max: usize) {
    if let Some((_, body)) = secs.iter_mut().find(|(h, _)| h.contains(key)) {
        let kept: Vec<String> = body
            .iter()
            .map(|l| l.trim_end().to_string())
            .filter(|l| !l.is_empty())
            .take(max)
            .collect();
        *body = kept;
    }
}

/// 临时文件 + rename：面板/注入随时可能在读，不能让它读到半截。
fn atomic_write(file: &Path, content: String) -> std::io::Result<()> {
    let tmp = file.with_extension("md.tmp");
    std::fs::write(&tmp, content)?;
    std::fs::rename(&tmp, file)
}

/// 仓库当前 commit（短 sha）。取不到就 None —— 这里不是版本管理，只是给条目一个坐标。
pub fn git_commit(workspace: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(workspace)
        .arg("rev-parse")
        .arg("--short")
        .arg("HEAD")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() || s.len() > 16 {
        None
    } else {
        Some(s)
    }
}

// ── 过期检测（第二步）───────────────────────────────────────────────────────
//
// 为什么必须有：一张不承认过期的进度卡比没有更危险 —— 三个月前的"入口在 X"会被当成事实
// 继续传下去。这里的做法很克制：**只在条目里引用了真实文件时才跟踪它**，文件变了就标
// "可能过期"，不改原文、不自动改写结论（改写就等于替模型思考）。
//
// 基线单独存 `.real/cognition.baseline.json`，键是**条目文本的哈希**：
// 条目一改，键就不匹配 ⇒ 自动视为"新写的"，旧基线自然失效，不需要额外的版本逻辑。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const BASELINE_FILE: &str = "cognition.baseline.json";
/// 超过这个大小就不做全文哈希：进度卡要的是"变没变"，不是密码学承诺。
const FP_HASH_MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct StaleItem {
    /// 条目原文（截断到可显示的长度）
    pub text: String,
    /// 它引用的文件（绝对路径）
    pub path: String,
    /// `changed` = 文件改过了；`missing` = 文件没了
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BaselineEntry {
    path: String,
    fp: String,
    at: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Baseline {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, BaselineEntry>,
}

fn baseline_path(workspace: &str) -> PathBuf {
    Path::new(workspace).join(REL_DIR).join(BASELINE_FILE)
}

/// 条目 → 稳定键。用 sha256 前 16 位十六进制：够短、够稳、不依赖条目顺序。
fn entry_key(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(text.trim().as_bytes());
    let d = h.finalize();
    d.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// 文件指纹：小文件用内容哈希（改一个字都能看出来），大文件退回 size+mtime。
fn file_fp(path: &Path) -> Option<String> {
    let md = std::fs::metadata(path).ok()?;
    if !md.is_file() {
        return None;
    }
    if md.len() <= FP_HASH_MAX_BYTES {
        use sha2::{Digest, Sha256};
        let bytes = std::fs::read(path).ok()?;
        let mut h = Sha256::new();
        h.update(&bytes);
        let d = h.finalize();
        return Some(format!("sha:{}", d.iter().take(12).map(|b| format!("{b:02x}")).collect::<String>()));
    }
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some(format!("mm:{}:{mtime}", md.len()))
}

/// 条目里引用的、**真实存在**的第一个文件。
///
/// 只在"看起来像路径"的 token 里找（含 `.` 且有目录分隔符或能解析到文件），
/// 并去掉 `file.rs:295` 这种行号尾巴 —— 宁可漏标，也不要把普通词当文件。
fn ref_of_entry(text: &str, workspace: &str) -> Option<(String, String)> {
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '（' | '）' | '(' | ')' | '【' | '】' | '「' | '」' | '，' | ',' | '；' | ';' | '、' | '。'
            )
    }) {
        let mut tok = raw.trim_matches(|c: char| {
            matches!(c, '`' | '"' | '\'' | '：' | ':' | '.' | '→' | '|' | '*' | '#' | '>' | '<')
        });
        if tok.len() < 3 || tok.len() > 200 || !tok.contains('.') {
            continue;
        }
        if tok.starts_with("http") || tok.contains("://") {
            continue;
        }
        // `path/file.rs:295` → 去掉行号（盘符的 `D:` 不能去：那里 i == 1）
        if let Some(i) = tok.rfind(':') {
            if i > 1 && tok[i + 1..].chars().all(|c| c.is_ascii_digit()) {
                tok = &tok[..i];
            }
        }
        let p = Path::new(tok);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            Path::new(workspace).join(p)
        };
        if abs.is_file() {
            let fp = file_fp(&abs)?;
            return Some((abs.to_string_lossy().to_string(), fp));
        }
    }
    None
}

fn load_baseline(workspace: &str) -> Baseline {
    std::fs::read_to_string(baseline_path(workspace))
        .ok()
        .and_then(|s| serde_json::from_str::<Baseline>(&s).ok())
        .unwrap_or_default()
}

fn save_baseline(workspace: &str, b: &Baseline) -> std::io::Result<()> {
    let dir = Path::new(workspace).join(REL_DIR);
    std::fs::create_dir_all(&dir)?;
    let json = serde_json::to_string_pretty(b).unwrap_or_else(|_| "{}".into());
    atomic_write(&dir.join(BASELINE_FILE), json + "\n")
}

/// 当前所有"语义条目"（阶段 + 接下来 + 规矩）。自动段不跟踪：它是流水，本来就该老。
fn semantic_entries(v: &View) -> Vec<String> {
    let mut out = Vec::new();
    if !v.stage.trim().is_empty() {
        out.push(v.stage.trim().to_string());
    }
    out.extend(v.next.iter().cloned());
    out.extend(v.rules.iter().cloned());
    out.extend(v.done.iter().cloned());
    out.extend(v.traps.iter().cloned());
    out
}

/// 建/刷新基线。
///
/// `recompute_all = false`（保存时）：**只给新条目建基线**，旧条目原样保留 ——
/// 否则用户随手改一句，全部"可能过期"都会消失，这个功能就废了。
/// `recompute_all = true`（用户点"已确认"）：全部重新取样，等于接受当前代码状态。
pub fn refresh_baseline(workspace: &str, recompute_all: bool) -> std::io::Result<()> {
    if workspace.trim().is_empty() {
        return Ok(());
    }
    let v = view(workspace);
    let mut base = load_baseline(workspace);
    let today = crate::agent::memory::journal::today();
    let mut next_map: BTreeMap<String, BaselineEntry> = BTreeMap::new();
    for text in semantic_entries(&v) {
        let key = entry_key(&text);
        if !recompute_all {
            if let Some(old) = base.entries.get(&key) {
                next_map.insert(key, old.clone());
                continue;
            }
        }
        if let Some((path, fp)) = ref_of_entry(&text, workspace) {
            next_map.insert(key, BaselineEntry { path, fp, at: today.clone() });
        }
    }
    base.version = 1;
    base.entries = next_map;
    save_baseline(workspace, &base)
}

/// 哪些条目"可能过期"。没引用文件、或引用的文件没变过的，都不报。
pub fn staleness(workspace: &str) -> Vec<StaleItem> {
    if workspace.trim().is_empty() {
        return Vec::new();
    }
    let base = load_baseline(workspace);
    if base.entries.is_empty() {
        return Vec::new();
    }
    let v = view(workspace);
    let mut out = Vec::new();
    for text in semantic_entries(&v) {
        let Some(b) = base.entries.get(&entry_key(&text)) else {
            continue;
        };
        let p = Path::new(&b.path);
        if !p.exists() {
            out.push(StaleItem { text: clip(&text, LINE_MAX), path: b.path.clone(), reason: "missing".into() });
            continue;
        }
        if file_fp(p).as_deref() != Some(b.fp.as_str()) {
            out.push(StaleItem { text: clip(&text, LINE_MAX), path: b.path.clone(), reason: "changed".into() });
        }
    }
    out
}

#[cfg(test)]
#[path = "cognition_tests.rs"]
mod cognition_tests;
