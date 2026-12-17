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
}
