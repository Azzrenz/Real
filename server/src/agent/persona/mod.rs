//! Agent 身份层：卡的存储与读取。
//!
//! 目录约定（与 skills 同构，一个 Agent 一个目录）：
//!
//! ```text
//! <data>/agents/<id>/AGENT.md          ← 真相源（可手改、可进 git）
//!         /<id>/history/<ts>.md        ← 卡的历史版本（每次改卡前自动存一份）
//! ```
//!
//! 边界：本模块只管**文件**（读、写、校验）。索引与开关在 `agents` 表（`db/repos.rs`），
//! HTTP 在 `routes/agents.rs`，装配在前缀里（`agent/context.rs`）。三处各管一段，不互相越界。

pub mod card;

use crate::path::data_root;
use card::CARD_MARKER;
use serde_json::Value;
use sqlx::SqlitePool;
use std::path::PathBuf;

pub use card::PersonaCard;

/// 卡文件名
pub const CARD_FILE: &str = "AGENT.md";

/// 目录名消毒：只留 ascii 小写字母、数字、连字符 —— 防路径逃逸，也防大小写重名。
pub fn sanitize_id(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// `<data>/agents/<id>/`。id 非法（空 / 逃逸）返回 None —— 上层必须据此拒绝，不许拼路径。
pub fn agent_dir(id: &str) -> Option<PathBuf> {
    let s = sanitize_id(id);
    if s.is_empty() {
        return None;
    }
    Some(data_root::agents_dir().join(s))
}

/// 读原始卡文本（不存在 = None，与「读失败」区分）
pub fn read_raw(id: &str) -> Option<String> {
    let p = agent_dir(id)?.join(CARD_FILE);
    std::fs::read_to_string(p).ok()
}

/// 读并解析。返回的错误是**人话**（哪个字段、怎么改），直接可以回给界面。
pub fn load(id: &str) -> Result<PersonaCard, String> {
    let raw = read_raw(id).ok_or_else(|| {
        format!(
            "Agent `{id}` 的卡文件不存在：应位于 {}",
            agent_dir(id)
                .map(|p| p.join(CARD_FILE).display().to_string())
                .unwrap_or_else(|| "<非法 id>".into())
        )
    })?;
    card::parse(&raw).map_err(|e| e.to_string())
}

/// 写卡：**先解析再落盘**——写进去一张解析不了的卡，等于给下一个路口埋雷。
pub fn save(id: &str, raw: &str) -> Result<PersonaCard, String> {
    let parsed = card::parse(raw).map_err(|e| e.to_string())?;
    let dir = agent_dir(id).ok_or_else(|| format!("非法 Agent id：`{id}`"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("建目录失败 {}：{e}", dir.display()))?;
    let path = dir.join(CARD_FILE);
    // 写盘是一笔小事务：先写临时文件再改名，避免半截文件被读到
    let tmp = dir.join(format!("{CARD_FILE}.tmp"));
    std::fs::write(&tmp, raw).map_err(|e| format!("写临时文件失败 {}：{e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("落盘失败 {}：{e}", path.display()))?;
    Ok(parsed)
}

// ── 修订史（P4）──

/// 修订史最多留多少份。人格改动是低频动作，留 30 份足够回溯，又不至于把磁盘养肥。
const HISTORY_KEEP: usize = 30;

fn history_dir(id: &str) -> Option<PathBuf> {
    Some(agent_dir(id)?.join("history"))
}

/// 改卡前存一份旧版（幂等：没有旧卡就什么也不做）。
///
/// 为什么在**写之前**存：修订史要回答"上一版长什么样"。存完再写，任何一次写入失败
/// 都不会丢旧卡；反过来则可能把唯一一份旧版覆盖掉。
pub fn snapshot(id: &str) -> Result<Option<String>, String> {
    let Some(old) = read_raw(id) else {
        return Ok(None);
    };
    let dir = history_dir(id).ok_or_else(|| format!("非法 Agent id：`{id}`"))?;
    snapshot_at(&dir, &old)
}

/// 存档实现（显式给目录：测试用临时目录，不碰真实数据根）。
fn snapshot_at(dir: &std::path::Path, old: &str) -> Result<Option<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("建修订史目录失败 {}：{e}", dir.display()))?;
    // 毫秒级时间戳：手快点两次也不会覆盖（同名时加 -2、-3 后缀）
    let base = chrono::Utc::now().format("%Y-%m-%dT%H-%M-%S%.3fZ").to_string();
    let mut name = format!("{base}.md");
    let mut n = 1;
    while dir.join(&name).exists() {
        n += 1;
        name = format!("{base}-{n}.md");
    }
    let p = dir.join(&name);
    std::fs::write(&p, old).map_err(|e| format!("写修订史失败 {}：{e}", p.display()))?;
    prune_at(dir);
    Ok(Some(name))
}

/// 只留最近 HISTORY_KEEP 份（文件名带时间戳，字典序即时间序）
fn prune_at(dir: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut names: Vec<String> = rd
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| n.ends_with(".md"))
        .collect();
    if names.len() <= HISTORY_KEEP {
        return;
    }
    names.sort();
    let drop_n = names.len() - HISTORY_KEEP;
    for n in names.into_iter().take(drop_n) {
        let _ = std::fs::remove_file(dir.join(n));
    }
}

/// 修订史列表：新的在前。`stamp` 是文件名主干（界面拿它取具体版本）。
pub fn list_history(id: &str) -> Vec<Value> {
    history_dir(id).map(|d| list_history_at(&d)).unwrap_or_default()
}

fn list_history_at(dir: &std::path::Path) -> Vec<Value> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, u64, String)> = Vec::new();
    for e in rd.flatten() {
        let Some(name) = e.file_name().to_str().map(str::to_string) else { continue };
        if !name.ends_with(".md") {
            continue;
        }
        let size = e.metadata().map(|m| m.len()).unwrap_or(0);
        out.push((name.trim_end_matches(".md").to_string(), size, name));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter()
        .map(|(stamp, size, file)| {
            serde_json::json!({"stamp": stamp, "bytes": size, "file": file})
        })
        .collect()
}

/// 读某一版原文。`stamp` 只允许文件名主干（拒绝分隔符与 ..，防路径逃逸）。
pub fn read_history(id: &str, stamp: &str) -> Option<String> {
    read_history_at(&history_dir(id)?, stamp)
}

fn read_history_at(dir: &std::path::Path, stamp: &str) -> Option<String> {
    if stamp.contains('/') || stamp.contains('\\') || stamp.contains("..") {
        return None;
    }
    std::fs::read_to_string(dir.join(format!("{stamp}.md"))).ok()
}

// ── 口径（P4.5）：把「你的规矩」写进卡里 ──

/// 口径段落标题。固定写法是刻意的：写法自由就统计不出来，也就看不到「像了几分」。
pub const RULE_SECTION: &str = "## 我的口径";
/// 说话样例段落标题。
pub const VOICE_SECTION: &str = "## 我说话的样子";

/// 纯函数版：给一段卡原文，返回（新原文, 是否已存在）。不碰磁盘，便于测。
pub fn append_rule_to_raw(raw: &str, rule: &str) -> Result<(String, bool), String> {
    let rule = rule.trim().trim_start_matches(['-', '*', ' ']).trim();
    if rule.is_empty() {
        return Err("口径不能为空".to_string());
    }
    let idx = raw
        .find(CARD_MARKER)
        .ok_or_else(|| format!("卡缺少 `{CARD_MARKER}` 标记，先修好卡再写口径"))?;
    let (head, tail) = raw.split_at(idx + CARD_MARKER.len());
    let line = format!("- {rule}");
    if tail.lines().any(|l| l.trim() == line) {
        return Ok((raw.to_string(), true));
    }
    Ok((
        format!("{head}{}", insert_under_section(tail, RULE_SECTION, &line)),
        false,
    ))
}

/// 把一行插进某个 `## 小节`；小节不存在就在末尾新建。
fn insert_under_section(text: &str, heading: &str, line: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let Some(h) = lines.iter().position(|l| l.trim() == heading) else {
        let mut s = text.trim_end().to_string();
        s.push_str(&format!("\n\n{heading}\n{line}\n"));
        return s;
    };
    let end = lines
        .iter()
        .enumerate()
        .skip(h + 1)
        .find(|(_, l)| l.trim_start().starts_with("## "))
        .map(|(i, _)| i)
        .unwrap_or(lines.len());
    let mut out: Vec<String> = lines[..end].iter().map(|s| s.to_string()).collect();
    while out.last().map(|s| s.trim().is_empty()).unwrap_or(false) {
        out.pop();
    }
    out.push(line.to_string());
    out.push(String::new());
    out.extend(lines[end..].iter().map(|s| s.to_string()));
    let mut s = out.join("\n");
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// 把几段"我自己的话"追加进卡的「## 我说话的样子」。
///
/// 与口径同一条纪律：先算后写、重复不写、写前存档由调用方做。
/// 返回（新原文, 新增条数, 已存在条数）。
pub fn append_voice_to_raw(raw: &str, samples: &[String]) -> Result<(String, usize, usize), String> {
    let idx = raw
        .find(CARD_MARKER)
        .ok_or_else(|| format!("卡缺少 `{CARD_MARKER}` 标记，先修好卡再写语料"))?;
    let (head, mut tail) = (
        raw[..idx + CARD_MARKER.len()].to_string(),
        raw[idx + CARD_MARKER.len()..].to_string(),
    );
    let (mut added, mut skipped) = (0usize, 0usize);
    for s in samples {
        let s = s.trim().trim_start_matches(['-', '*', ' ']).trim();
        if s.is_empty() {
            continue;
        }
        let line = format!("- 「{s}」");
        if tail.lines().any(|l| l.trim() == line) {
            skipped += 1;
            continue;
        }
        tail = insert_under_section(&tail, VOICE_SECTION, &line);
        added += 1;
    }
    Ok((format!("{head}{tail}"), added, skipped))
}

/// 卡里「你的成分」：口径条数、语料段数、总字数。读不到卡返回 None。
pub fn card_stats(id: &str) -> Option<(usize, usize, usize)> {
    let raw = read_raw(id)?;
    let idx = raw.find(CARD_MARKER)?;
    let body = raw[idx + CARD_MARKER.len()..].trim();
    Some((
        count_section_lines(body, RULE_SECTION),
        count_section_lines(body, VOICE_SECTION),
        body.chars().count(),
    ))
}

/// 数某一小节里"有内容的行"（跳过空行、注释、子标题）。
fn count_section_lines(body: &str, heading: &str) -> usize {
    let mut inside = false;
    let mut n = 0;
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with("## ") {
            inside = t == heading;
            continue;
        }
        if !inside || t.is_empty() || t.starts_with("<!--") {
            continue;
        }
        n += 1;
    }
    n
}

/// 会话 → 人格块（`None` = 用默认人格）。
///
/// 取不到卡时**回落默认并告警**，不阻断任务：一个 Agent 的卡写坏了，不该让整个会话打不开。
/// 但降级必须留痕——否则「我以为在用阿罗，其实一直在用默认人格」是最难查的那类问题。
pub async fn block_for_session(pool: &SqlitePool, session_id: &str) -> Option<String> {
    let agent_id = crate::db::repos::get_session_agent_id(pool, session_id)
        .await
        .ok()
        .flatten()?;
    block_for_agent(&agent_id)
}

/// 指定 Agent 的人格块（房间里的"这一棒由谁跑"）。
///
/// 读不到就回落默认人格并告警 —— 与 [`block_for_session`] 同一个口径：
/// 一个人的卡写坏了，不该让整间房停下来；但降级必须留痕。
pub fn block_for_agent(agent_id: &str) -> Option<String> {
    if agent_id.trim().is_empty() {
        return None;
    }
    match load(agent_id) {
        Ok(c) => Some(card::render(&c)),
        Err(e) => {
            tracing::warn!(agent = %agent_id, error = %e, "Agent 卡读取失败，本轮回落默认人格");
            None
        }
    }
}

/// 播种：agents 表为空时建一个默认 Agent（幂等）。
///
/// 为什么要播：**没有 Agent 的界面等于没有身份层**——用户第一次打开就该看到一个能改的名字，
/// 而不是先读文档再手写文件。删掉它不影响任何逻辑（会话回落默认人格）。
pub async fn seed_if_empty(pool: &SqlitePool) {
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agents")
        .fetch_one(pool)
        .await
        .unwrap_or(0);
    if n > 0 {
        return;
    }
    let raw = DEFAULT_AGENT_CARD;
    match save("real", raw) {
        Ok(c) => {
            let r = crate::db::repos::upsert_agent(
                pool,
                "real",
                &c.name,
                &c.role,
                &c.avatar,
                &c.model,
                &card::hash(raw),
            )
            .await;
            match r {
                Ok(_) => tracing::info!("已播种默认 Agent（agents/real/AGENT.md）"),
                Err(e) => tracing::warn!(error = %e, "默认 Agent 入库失败"),
            }
        }
        Err(e) => tracing::warn!(error = %e, "默认 Agent 卡写入失败"),
    }
}

const DEFAULT_AGENT_CARD: &str = r#"---
name: Real
role: 通用办事员
avatar: ◇
model:
skills: []
---

<!-- #card -->
你是这台机器上的通用办事员：读代码、改文件、跑命令、查资料，把任务推到能验收为止。
不确定就动手查，不猜；判不出来就说判不出来，不编。
要交活的时候给文件名和字节数，不给形容词。
"#;

#[cfg(test)]
mod persona_tests {
    use super::*;

    #[test]
    fn sanitize_strips_traversal_and_case() {
        assert_eq!(sanitize_id("A/B\\C"), "a-b-c");
        assert_eq!(sanitize_id("../etc/passwd"), "etc-passwd");
        assert_eq!(sanitize_id("  Real-Agent  "), "real-agent");
        assert_eq!(sanitize_id("阿罗"), "", "非 ascii 名字不能当 id（名字走 name 字段）");
        assert!(agent_dir("").is_none(), "空 id 不许拼路径");
        assert!(agent_dir("..").is_none(), "纯符号 id 消毒后为空，必须拒绝");
    }

    #[test]
    fn default_card_is_valid() {
        let c = card::parse(DEFAULT_AGENT_CARD).expect("播种卡必须自己能解析——否则第一次启动就告警");
        assert_eq!(c.name, "Real");
        assert!(c.body.contains("通用办事员"));
    }

    #[test]
    fn save_rejects_broken_card_before_touching_disk() {
        // 缺标记的卡：解析即失败，目录都不该被创建
        assert!(save("tmp-test-broken", "---\nname: X\n---\n\n没有标记").is_err());
    }

    #[test]
    fn history_keeps_each_version_and_reads_back() {
        let dir = std::env::temp_dir().join(format!("real_persona_hist_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = snapshot_at(&dir, "版本一").unwrap().unwrap();
        let b = snapshot_at(&dir, "版本二").unwrap().unwrap();
        assert_ne!(a, b, "毫秒级时间戳：同一秒连点两次也不覆盖");
        let list = list_history_at(&dir);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["stamp"], b.trim_end_matches(".md"), "新的在前");
        assert_eq!(read_history_at(&dir, a.trim_end_matches(".md")).unwrap(), "版本一");
        // 版本名不接受路径分隔符/上跳：界面传什么都不能越出 history/
        assert!(read_history_at(&dir, "../AGENT").is_none());
        assert!(read_history_at(&dir, "..\\AGENT").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_prunes_to_keep_limit() {
        let dir = std::env::temp_dir().join(format!("real_persona_prune_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..(HISTORY_KEEP + 5) {
            std::fs::write(dir.join(format!("2026-01-01T00-00-{i:03}.md")), "x").unwrap();
        }
        prune_at(&dir);
        assert_eq!(list_history_at(&dir).len(), HISTORY_KEEP, "修订史不能无限长");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── 口径写入卡（P4.5）──

    const BASE_CARD: &str = "---\nname: 阿罗\nrole: 管归档\n---\n\n<!-- #card -->\n你叫阿罗，只管归档。\n";

    #[test]
    fn append_rule_creates_section_once_and_stays_idempotent() {
        let (once, already) = append_rule_to_raw(BASE_CARD, "先给结论，再补细节").unwrap();
        assert!(!already);
        assert!(once.contains(RULE_SECTION), "没有这一节就新建: {once}");
        assert!(once.contains("- 先给结论，再补细节"));

        let (twice, already2) = append_rule_to_raw(&once, "先给结论，再补细节").unwrap();
        assert!(already2, "同一句不写第二遍");
        assert_eq!(twice, once.trim_end().to_string() + "\n", "重复调用不改文件内容");

        let (three, _) = append_rule_to_raw(&once, "交付给文件名和字节数").unwrap();
        assert_eq!(three.matches(RULE_SECTION).count(), 1, "只该有一节");
        assert_eq!(
            three.lines().filter(|l| l.trim_start().starts_with("- ")).count(),
            2,
            "两条口径在同一节下（注意别拿 `- ` 数正文：`<!-- -->` 里也有）"
        );
        // 第二轮插在节尾，不会跑到别的段落里
        assert!(three.find("先给结论").unwrap() < three.find("文件名").unwrap());
    }

    #[test]
    fn append_rule_respects_other_sections() {
        let with_voice = format!(
            "{BASE_CARD}\n{}\n- 「先说结论：能做，但不建议。」\n",
            VOICE_SECTION
        );
        let (out, _) = append_rule_to_raw(&with_voice, "不要用形容词").unwrap();
        let rule_at = out.find("- 不要用形容词").unwrap();
        let voice_at = out.find(VOICE_SECTION).unwrap();
        assert!(voice_at < rule_at, "口径要单独成节，别混进语料里: {out}");
    }

    #[test]
    fn append_rule_rejects_empty_and_missing_marker() {
        assert!(append_rule_to_raw(BASE_CARD, "   ").is_err());
        assert!(append_rule_to_raw("---\nname: X\n---\n\n没有标记", "规矩").is_err());
    }

    #[test]
    fn card_stats_counts_rules_and_voice() {
        let body = format!(
            "<!-- #card -->\n你叫阿罗。\n\n{RULE_SECTION}\n- 先给结论\n- 给文件名\n\n{VOICE_SECTION}\n- 「能做，但不建议。」\n"
        );
        assert_eq!(count_section_lines(&body, RULE_SECTION), 2);
        assert_eq!(count_section_lines(&body, VOICE_SECTION), 1);
        assert_eq!(count_section_lines(&body, "## 不存在的节"), 0);
    }

    // ── 语料写入卡（P4.5）──

    #[test]
    fn voice_goes_into_its_own_section_and_is_idempotent() {
        let samples = vec!["先给结论：能做，但不建议。".to_string(), "别给我形容词。".to_string()];
        let (out, added, skipped) = append_voice_to_raw(BASE_CARD, &samples).unwrap();
        assert_eq!((added, skipped), (2, 0));
        assert!(out.contains(VOICE_SECTION));
        assert!(out.contains("- 「先给结论：能做，但不建议。」"), "原话要原样带着引号存");

        let (again, added2, skipped2) = append_voice_to_raw(&out, &samples).unwrap();
        assert_eq!((added2, skipped2), (0, 2), "同一句不写第二遍");
        assert_eq!(again.trim_end(), out.trim_end());
    }

    #[test]
    fn voice_and_rules_coexist_without_mixing() {
        let (with_rule, _) = append_rule_to_raw(BASE_CARD, "先给结论").unwrap();
        let (out, added, _) = append_voice_to_raw(&with_rule, &["就这么办".to_string()]).unwrap();
        assert_eq!(added, 1);
        assert!(out.find(RULE_SECTION).unwrap() < out.find(VOICE_SECTION).unwrap());
        assert_eq!(count_section_lines(&out, RULE_SECTION), 1);
        assert_eq!(count_section_lines(&out, VOICE_SECTION), 1);
    }
}
