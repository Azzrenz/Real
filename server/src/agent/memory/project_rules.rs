//! 项目总纲：**属于这个项目组的常驻规矩 / 开发流程**。
//!
//! 与 `cognition.md`（现在到哪一步 / 接下来，会频繁变化）分开：
//! 这里放稳定的「这个项目该怎么干」——构建/验证流程、UI 契约、踩过的坑。
//! 文件位置 `<项目根>/.real/PROJECT.md`，跟着项目走、可手改、可进项目备份。
//!
//! 注入方式：在该项目里干活时**每轮全文自动注入**（有字数上限），
//! 不靠触发词命中、不靠模型主动 `read` —— 也就是"零调用"直接明白。
//! 后台采纳（experiences/skills）的候选在确认后会自动追加到这里对应项目。

use std::path::{Path, PathBuf};

pub const REL_DIR: &str = ".real";
pub const REL_FILE: &str = "PROJECT.md";
/// 每轮注入的总纲字数上限（字符）：够放项目流程，不至于把上下文撑爆。
pub const INJECT_CHARS: usize = 3600;
/// 自动追加条目的正文上限。
const APPEND_BODY_CHARS: usize = 600;
/// 块首标题：类目权重/对模型识别都靠这一行。
pub const BLOCK_TITLE: &str = "【项目总纲 · 常驻】";

const DEFAULT_HEAD: &str = "# 项目总纲\n\n\
> 这个项目组的固定流程与约定：在本项目里每轮自动注入，不需要调用技能或读取文件。\n";

/// `<workspace>/.real/PROJECT.md`
pub fn path_of(workspace: &str) -> PathBuf {
    Path::new(workspace.trim()).join(REL_DIR).join(REL_FILE)
}

/// 文件存在就返回全文；不存在返回 None。
pub fn read(workspace: &str) -> Option<String> {
    let ws = workspace.trim();
    if ws.is_empty() {
        return None;
    }
    std::fs::read_to_string(path_of(ws)).ok()
}

pub fn exists(workspace: &str) -> bool {
    !workspace.trim().is_empty() && path_of(workspace).is_file()
}

/// 剥掉 HTML 注释（给人看的注记不进提示词），与 context::section 的纪律一致。
fn strip_html_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("<!--") {
        out.push_str(&rest[..i]);
        match rest[i..].find("-->") {
            Some(j) => rest = &rest[i + j + 3..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// 写盘：先写临时文件再改名，避免半截文件被下一轮读到。
pub fn write(workspace: &str, text: &str) -> Result<(), String> {
    let ws = workspace.trim();
    if ws.is_empty() {
        return Err("工作区为空，无法写项目总纲".into());
    }
    let file = path_of(ws);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("建目录失败 {}：{e}", dir.display()))?;
    }
    let tmp = file.with_file_name("PROJECT.md.tmp");
    let body = format!("{}\n", text.trim_end());
    std::fs::write(&tmp, body).map_err(|e| format!("写临时文件失败 {}：{e}", tmp.display()))?;
    if file.exists() {
        // Windows rename 不允许覆盖已存在文件
        let _ = std::fs::remove_file(&file);
    }
    std::fs::rename(&tmp, &file).map_err(|e| format!("落盘失败 {}：{e}", file.display()))?;
    Ok(())
}

/// 追加一条「## 标题」小节；同标题已存在则跳过（幂等）。
/// 返回是否真的写入了。
pub fn append_section(workspace: &str, title: &str, body: &str) -> Result<bool, String> {
    let ws = workspace.trim();
    if ws.is_empty() {
        return Ok(false);
    }
    let one_line = title.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    let title: String = one_line.chars().take(48).collect();
    if title.is_empty() {
        return Ok(false);
    }
    let body = body.trim();
    if body.is_empty() {
        return Ok(false);
    }
    let mut body: String = body.chars().take(APPEND_BODY_CHARS).collect();
    if body.chars().count() >= APPEND_BODY_CHARS {
        body.push('…');
    }
    let mut text = read(ws).unwrap_or_else(|| DEFAULT_HEAD.to_string());
    let heading = format!("## {title}");
    if text.lines().any(|l| l.trim() == heading) {
        return Ok(false);
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    if !text.ends_with("\n\n") {
        text.push('\n');
    }
    text.push_str(&format!("{heading}\n\n{body}\n"));
    write(ws, &text)?;
    Ok(true)
}

/// 每轮注入块（文件不存在 / 全空 → 空串，不占上下文）。
pub fn render_for_prompt(workspace: &str, cap_chars: usize) -> String {
    let Some(text) = read(workspace) else {
        return String::new();
    };
    let mut body = strip_html_comments(&text);
    if body.is_empty() {
        return String::new();
    }
    let cap = if cap_chars == 0 { INJECT_CHARS } else { cap_chars };
    if body.chars().count() > cap {
        let mut cut: String = body.chars().take(cap).collect();
        cut.push_str("\n…（项目总纲超长已截断，完整内容见上面的文件）");
        body = cut;
    }
    format!(
        "{BLOCK_TITLE}（{}；属于本项目组的固定流程与约定，已全文给出——不需要再搜索、读取文件或调用技能去查，直接照办；和系统纪律同级，用户本轮明确要求优先）\n{}\n",
        path_of(workspace).display(),
        body
    )
}

/// 项目根已有手册 `AGENTS.md`（别处 / 用户手写）：自动变成常驻层的一部分。
pub const AGENTS_FILE: &str = "AGENTS.md";
/// 小手册全文注入上限（字符）：超过就只给目录索引，按需 read。
pub const AGENTS_FULL_CHARS: usize = 1400;
/// 目录索引块上限（字符）。
pub const AGENTS_INDEX_CHARS: usize = 1200;

/// 兼容层：把项目根已有的 `AGENTS.md` 自动接进常驻注入——
/// 小文件全文注入（零调用）；大文件（如 25KB 的 Clef 手册）只注入目录索引，
/// 模型看到有哪些章节，任务碰到哪节再 `read`，不白占上下文也不等于没给。
pub fn render_agents_index(workspace: &str, cap_chars: usize) -> String {
    let ws = workspace.trim();
    if ws.is_empty() {
        return String::new();
    }
    let path = Path::new(ws).join(AGENTS_FILE);
    let raw = match std::fs::read_to_string(&path) {
        Ok(r) => r,
        Err(_) => return String::new(),
    };
    let body = strip_html_comments(&raw);
    if body.is_empty() {
        return String::new();
    }
    let cap = if cap_chars == 0 { AGENTS_INDEX_CHARS } else { cap_chars };
    let total = body.chars().count();
    if total <= AGENTS_FULL_CHARS && total <= cap {
        return format!(
            "【项目 AGENTS.md · 已全文注入】（{}；本项目已有手册，与项目总纲同等有效；冲突时以更新的项目总纲 / 用户本轮明确要求为准）\n{}\n",
            path.display(),
            body
        );
    }
    let mut heads: Vec<String> = Vec::new();
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with("## ") || t.starts_with("# ") {
            let h = t.trim_start_matches('#').trim();
            if !h.is_empty() && !heads.iter().any(|x| x == h) {
                heads.push(h.chars().take(44).collect());
            }
        }
    }
    let mut out = format!(
        "【项目 AGENTS.md · 目录索引】（{}，共 {} 字，未全文注入；本项目已有手册。任务涉及相关章节时先 read 该文件对应小节，别凭记忆猜内容；冲突时以更新的项目总纲 / 用户本轮要求为准）\n",
        path.display(),
        total
    );
    if heads.is_empty() {
        let pre: String = body.chars().take(600).collect();
        out.push_str(&format!("{pre}…\n"));
    } else {
        for h in heads.iter().take(40) {
            out.push_str(&format!("- {h}\n"));
        }
    }
    if out.chars().count() > cap {
        let mut cut: String = out.chars().take(cap).collect();
        cut.push_str("…\n");
        out = cut;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_ws(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "real_project_rules_{tag}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn render_and_append_roundtrip() {
        let ws = tmp_ws("render");
        let ws_s = ws.to_string_lossy().to_string();
        assert!(render_for_prompt(&ws_s, 0).is_empty(), "没有文件时不注入");
        assert!(append_section(&ws_s, "构建验证", "改完跑 cargo build -p clef-cli 再启动验证").unwrap());
        assert!(!append_section(&ws_s, "构建验证", "重复不应该再写一遍").unwrap(), "同标题幂等");
        let block = render_for_prompt(&ws_s, 0);
        assert!(block.contains(BLOCK_TITLE));
        assert!(block.contains("构建验证"));
        assert!(block.contains("cargo build -p clef-cli"));
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn comments_stripped_and_cap_applied() {
        let ws = tmp_ws("cap");
        let ws_s = ws.to_string_lossy().to_string();
        write(&ws_s, "<!-- 注记 -->\n正文第一行\n第二行很长很长").unwrap();
        let block = render_for_prompt(&ws_s, 6);
        assert!(!block.contains("注记"), "注释不应注入");
        assert!(block.contains("正文第一行"));
        assert!(block.contains("已截断"));
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn agents_md_small_is_inlined_and_large_is_indexed() {
        let ws = tmp_ws("agents");
        let ws_s = ws.to_string_lossy().to_string();
        assert!(render_agents_index(&ws_s, 0).is_empty(), "没有 AGENTS.md 不注入");
        // 小手册：全文注入（零调用）
        std::fs::write(ws.join("AGENTS.md"), "# 手册\n铁律：改完必须启动 GUI 验证\n").unwrap();
        let small = render_agents_index(&ws_s, 0);
        assert!(small.contains("已全文注入"));
        assert!(small.contains("改完必须启动 GUI 验证"));
        // 大手册：只给目录索引 + 提示按需 read，不把正文全灌进去
        let mut big = String::from("# 大手册\n\n");
        for i in 1..=60 {
            big.push_str(&format!("## 第{i}节 规则标题\n{}\n\n", "正文细节".repeat(20)));
        }
        std::fs::write(ws.join("AGENTS.md"), &big).unwrap();
        let idx = render_agents_index(&ws_s, 0);
        assert!(idx.contains("目录索引"), "大手册应走索引");
        assert!(idx.contains("第1节 规则标题"));
        assert!(!idx.contains("正文细节正文细节正文细节"), "大手册不应全文注入");
        assert!(idx.chars().count() <= AGENTS_INDEX_CHARS + 8);
        let _ = std::fs::remove_dir_all(&ws);
    }
}
