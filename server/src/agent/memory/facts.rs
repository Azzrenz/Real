//! 长期记忆文件化：`longterm/memory.md` 索引 + `facts/<id>.md` 一条事实一个文件。
//! 旧 `longterm/{project,rules,decisions}.md` 首次访问拆成事实（旧文件保留归档）；
//! 整理只写 `proposals.json` 提案，批准（approve）后才落盘：add / merge / retire（移到 retired/）。
//!
//! 经验（文件存储 / 幂等）：索引由代码按确定性排序重建（先写事实再重建），模型只写事实文件；同输入必须同字节。
//! 经验（提案 / 审计）：自动流程只出提案、批准才写；退休保留归档不硬删，可追溯。
//! 经验（迁移 / 兼容）：旧文件不删不改，解析跳过标题与模板说明行；事实 ID 由内容哈希生成，迁移可重复执行。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

use super::journal::{self, LONGTERM_KINDS};

pub const INDEX_FILE: &str = "memory.md";
pub const FACTS_SUBDIR: &str = "facts";
pub const PROPOSALS_FILE: &str = "proposals.json";

#[derive(Debug, Clone, Serialize)]
pub struct Fact {
    pub id: String,
    pub kind: String,
    pub summary: String,
    pub text: String,
    pub file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Proposal {
    pub id: String,
    /// add | merge | retire
    pub op: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub text: String,
    /// merge / retire 的目标事实 id
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub created_at: String,
}

pub fn facts_dir(workspace: &str) -> PathBuf {
    journal::longterm_dir(workspace).join(FACTS_SUBDIR)
}

pub fn index_path(workspace: &str) -> PathBuf {
    journal::longterm_dir(workspace).join(INDEX_FILE)
}

pub fn proposals_path(workspace: &str) -> PathBuf {
    journal::longterm_dir(workspace).join(PROPOSALS_FILE)
}

fn valid_kind_or(kind: &str) -> &'static str {
    LONGTERM_KINDS
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map(|(k, _, _)| *k)
        .unwrap_or("project")
}

fn fnv_hex(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in s.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

fn clip(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        t.to_string()
    } else {
        let mut o: String = t.chars().take(max).collect();
        o.push('…');
        o
    }
}

fn today() -> String {
    (chrono::Utc::now() + chrono::Duration::hours(8))
        .format("%Y-%m-%d")
        .to_string()
}

fn bigrams(text: &str) -> HashSet<String> {
    crate::agent::memory::turn_workflow::bigrams(text)
}

fn similar(a: &str, b: &str) -> f32 {
    let (ga, gb) = (bigrams(a), bigrams(b));
    if ga.is_empty() || gb.is_empty() {
        return 0.0;
    }
    let inter = ga.iter().filter(|g| gb.contains(*g)).count();
    let uni = ga.len() + gb.len() - inter;
    if uni == 0 {
        0.0
    } else {
        inter as f32 / uni as f32
    }
}

fn normalize_fact(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 解析一条事实文件：元数据（`<!-- kind: rules -->` 可选）+ 正文；摘要 = 正文首行。
fn parse_fact_file(id: &str, raw: &str) -> Fact {
    let mut kind = String::new();
    let mut body_lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if body_lines.is_empty() {
            if let Some(rest) = t.strip_prefix("<!--").and_then(|x| x.strip_suffix("-->")) {
                for kv in rest.split(';') {
                    if let Some((k, v)) = kv.split_once(':') {
                        if k.trim() == "kind" {
                            kind = v.trim().to_string();
                        }
                    }
                }
                continue;
            }
            if t.is_empty() {
                continue;
            }
        }
        body_lines.push(line.to_string());
    }
    let text = normalize_fact(&body_lines.join("\n"));
    if kind.is_empty() {
        kind = id.split('-').next().unwrap_or("").to_string();
    }
    let kind = valid_kind_or(&kind).to_string();
    let summary = clip(
        text.lines().find(|l| !l.trim().is_empty()).unwrap_or(&text),
        90,
    );
    Fact {
        id: id.to_string(),
        kind,
        summary,
        text,
        file: format!("{FACTS_SUBDIR}/{id}.md"),
    }
}

fn write_fact_file(workspace: &str, id: &str, kind: &str, text: &str, source: &str) -> std::io::Result<PathBuf> {
    let dir = facts_dir(workspace);
    std::fs::create_dir_all(&dir)?;
    let p = dir.join(format!("{id}.md"));
    let body = format!(
        "<!-- kind: {kind}; source: {source}; created: {} -->\n{}\n",
        today(),
        text.trim()
    );
    std::fs::write(&p, body)?;
    Ok(p)
}

/// 读全部事实（按 kind 顺序 + id）。
pub fn list_facts(workspace: &str) -> Vec<Fact> {
    let dir = facts_dir(workspace);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<Fact> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("md") {
                return None;
            }
            let id = p.file_stem()?.to_string_lossy().to_string();
            let raw = std::fs::read_to_string(&p).ok()?;
            let f = parse_fact_file(&id, &raw);
            if f.text.trim().is_empty() {
                return None;
            }
            Some(f)
        })
        .collect();
    let order = |k: &str| -> usize {
        LONGTERM_KINDS
            .iter()
            .position(|(x, _, _)| *x == k)
            .unwrap_or(9)
    };
    out.sort_by(|a, b| order(&a.kind).cmp(&order(&b.kind)).then(a.id.cmp(&b.id)));
    out
}

/// 重建 `longterm/memory.md` 索引（自动；模型/人不用手工维护）。返回索引文本。
pub fn rebuild_index(workspace: &str) -> String {
    let facts = list_facts(workspace);
    let dir = facts_dir(workspace);
    let _ = std::fs::create_dir_all(&dir);
    let mut out = String::from("# 项目长期记忆索引（memory.md · 自动生成）\n\n一条事实一个文件：`facts/<id>.md`；本索引只列摘要，细节按需 `read` 对应文件。\n");
    if facts.is_empty() {
        out.push_str("\n（还没有长期事实——跨任务成立的结论写在 `facts/` 里，或走 Memory 页的整理提案。）\n");
    }
    for (kind, judge, _) in LONGTERM_KINDS {
        let items: Vec<&Fact> = facts.iter().filter(|f| f.kind == kind).collect();
        out.push_str(&format!("\n## {kind}（{}）· {}\n", items.len(), clip(judge, 40)));
        for f in items {
            out.push_str(&format!("- {} → `{}`\n", f.summary, f.file));
        }
    }
    let _ = std::fs::write(index_path(workspace), &out);
    out
}

/// 旧版三类大 md → facts（首次访问迁移；旧文件原样保留作归档）。返回是否迁移出了事实。
fn migrate_legacy(workspace: &str) -> bool {
    let mut any = false;
    for (kind, _, _) in LONGTERM_KINDS {
        let p = journal::longterm_path(workspace, kind);
        let Ok(raw) = std::fs::read_to_string(&p) else {
            continue;
        };
        for line in raw.lines() {
            let mut t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            // 模板说明行（全角括号包起来的提示）与 Markdown 引用不算事实
            if (t.starts_with('（') && t.ends_with('）')) || t.starts_with('>') {
                continue;
            }
            t = t.trim_start_matches(['-', '*', '+', ' ']).trim();
            // 去掉 1. / 1) 序号
            let t2 = t.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ')' || c == '、');
            if t2.trim().chars().count() >= 4 {
                t = t2.trim();
            }
            if t.chars().count() < 4 {
                continue;
            }
            let text = normalize_fact(t);
            let id = format!("{kind}-legacy-{}", &fnv_hex(&text)[..8]);
            if !facts_dir(workspace).join(format!("{id}.md")).exists() {
                if write_fact_file(workspace, &id, kind, &text, "legacy-migrate").is_ok() {
                    any = true;
                }
            }
        }
    }
    any
}

/// 确保文件化记忆已就绪：facts 为空时尝试从旧三类 md 迁移，并重建索引。
pub fn ensure_store(workspace: &str) -> bool {
    if workspace.trim().is_empty() {
        return false;
    }
    let mut facts = list_facts(workspace);
    if facts.is_empty() {
        if migrate_legacy(workspace) {
            facts = list_facts(workspace);
        }
    }
    if !facts.is_empty() || index_path(workspace).exists() {
        rebuild_index(workspace);
        return true;
    }
    false
}

/// 长期知识注入块（`memory.md` 索引，≤ cap 字；细节按需 read facts/<id>.md）。
pub fn longterm_block(workspace: &str, cap_chars: usize) -> String {
    if workspace.trim().is_empty() {
        return String::new();
    }
    if !ensure_store(workspace) {
        return String::new();
    }
    let idx = std::fs::read_to_string(index_path(workspace)).unwrap_or_default();
    let idx = idx.trim();
    if idx.is_empty() {
        return String::new();
    }
    let head = format!(
        "【项目长期知识 · memory.md 索引】{}\n（文件化记忆：一条事实一个文件 `facts/`。索引已列出摘要，**细节按需 read 对应文件**；要更新走 facts/ 或 Memory 页提案，别整篇重写。）\n\n",
        index_path(workspace).display()
    );
    let budget = cap_chars.saturating_sub(head.chars().count()).max(400);
    let shown: String = if idx.chars().count() > budget {
        let mut t: String = idx.chars().take(budget.saturating_sub(1)).collect();
        t.push('…');
        t
    } else {
        idx.to_string()
    };
    format!("{head}{shown}")
}

/// 新增一条事实（同文去重：已存在则返回已有 id）。返回值：新/已有 fact id。
pub fn add_fact(workspace: &str, kind: &str, text: &str, source: &str) -> Result<String, String> {
    let text = normalize_fact(text);
    if text.chars().count() < 4 {
        return Err("事实内容太短".into());
    }
    if text.chars().count() > 1200 {
        return Err("事实过长（>1200 字，分条写）".into());
    }
    let kind = valid_kind_or(kind);
    let existing = list_facts(workspace);
    if let Some(f) = existing.iter().find(|f| f.kind == kind && f.text == text) {
        return Ok(f.id.clone());
    }
    let id = format!("{kind}-{}", &fnv_hex(&format!("{kind}|{text}"))[..10]);
    write_fact_file(workspace, &id, kind, &text, source).map_err(|e| format!("写事实失败：{e}"))?;
    rebuild_index(workspace);
    Ok(id)
}

/// 合并/改写一条已有事实（merge 提案批准用）。
pub fn rewrite_fact(workspace: &str, target_id: &str, new_text: &str, source: &str) -> Result<(), String> {
    let facts = list_facts(workspace);
    let Some(f) = facts.iter().find(|f| f.id == target_id) else {
        return Err(format!("目标事实不存在：{target_id}"));
    };
    let text = normalize_fact(new_text);
    if text.chars().count() < 4 {
        return Err("事实内容太短".into());
    }
    write_fact_file(workspace, &f.id, &f.kind, &text, source).map_err(|e| format!("写事实失败：{e}"))?;
    rebuild_index(workspace);
    Ok(())
}

/// 退休一条事实：移到 `longterm/retired/`（不直接删，留追溯）。
pub fn retire_fact(workspace: &str, target_id: &str) -> Result<(), String> {
    let p = facts_dir(workspace).join(format!("{target_id}.md"));
    if !p.exists() {
        return Err(format!("目标事实不存在：{target_id}"));
    }
    let rd = journal::longterm_dir(workspace).join("retired");
    let _ = std::fs::create_dir_all(&rd);
    std::fs::rename(&p, rd.join(format!("{target_id}.md"))).map_err(|e| format!("退休失败：{e}"))?;
    rebuild_index(workspace);
    Ok(())
}

// ── 整理提案（只出提案；批准后才写）────────────────────────────────

pub fn list_proposals(workspace: &str) -> Vec<Proposal> {
    let Ok(raw) = std::fs::read_to_string(proposals_path(workspace)) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<Proposal>>(&raw).unwrap_or_default()
}

fn save_proposals(workspace: &str, list: &[Proposal]) -> Result<(), String> {
    let dir = journal::longterm_dir(workspace);
    let _ = std::fs::create_dir_all(&dir);
    let body = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(proposals_path(workspace), body).map_err(|e| format!("写提案失败：{e}"))
}

/// 新增提案（同 op+文本/目标 去重）。返回新提案（去重则 None）。
pub fn add_proposal(
    workspace: &str,
    op: &str,
    kind: &str,
    text: &str,
    target: &str,
    reason: &str,
    source: &str,
) -> Option<Proposal> {
    if workspace.trim().is_empty() || !matches!(op, "add" | "merge" | "retire") {
        return None;
    }
    let text = normalize_fact(text);
    if (op == "add" || op == "merge") && text.chars().count() < 4 {
        return None;
    }
    if (op == "retire" || op == "merge") && target.trim().is_empty() {
        return None;
    }
    let mut list = list_proposals(workspace);
    let dup = list.iter().any(|p| {
        p.op == op
            && p.target == target.trim()
            && (p.text == text || (op == "retire" && p.target == target.trim()))
    });
    if dup {
        return None;
    }
    let id = format!("prop-{}", &fnv_hex(&format!("{op}|{kind}|{target}|{text}"))[..10]);
    let p = Proposal {
        id,
        op: op.to_string(),
        kind: valid_kind_or(kind).to_string(),
        text,
        target: target.trim().to_string(),
        reason: clip(reason, 120),
        source: source.to_string(),
        created_at: today(),
    };
    list.push(p.clone());
    save_proposals(workspace, &list).ok()?;
    Some(p)
}

/// 批准提案：落盘（add→新事实；merge→改写目标；retire→移入 retired/），并从提案列表移除。
pub fn approve_proposal(workspace: &str, id: &str) -> Result<Proposal, String> {
    let mut list = list_proposals(workspace);
    let pos = list
        .iter()
        .position(|p| p.id == id)
        .ok_or_else(|| format!("提案不存在：{id}"))?;
    let p = list[pos].clone();
    match p.op.as_str() {
        "add" => {
            add_fact(workspace, &p.kind, &p.text, &format!("proposal:{}", p.source))?;
        }
        "merge" => {
            rewrite_fact(workspace, &p.target, &p.text, &format!("proposal:{}", p.source))?;
        }
        "retire" => {
            retire_fact(workspace, &p.target)?;
        }
        other => return Err(format!("未知提案类型：{other}")),
    }
    list.remove(pos);
    save_proposals(workspace, &list)?;
    Ok(p)
}

pub fn reject_proposal(workspace: &str, id: &str) -> Result<(), String> {
    let mut list = list_proposals(workspace);
    let before = list.len();
    list.retain(|p| p.id != id);
    if list.len() == before {
        return Err(format!("提案不存在：{id}"));
    }
    save_proposals(workspace, &list)
}

/// 离线整理（consolidate）调用：把「跨会话复现晋升的全局工作流卡」变成**长期事实 add 提案**
/// （每个有会话的项目工作区一份；已在事实/已有提案里相似 → 跳过）。只出提案，批准才写入 facts。
pub async fn propose_from_workflows(pool: &sqlx::SqlitePool) -> usize {
    let workspaces: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT workspace FROM sessions WHERE workspace IS NOT NULL AND TRIM(workspace) <> '' LIMIT 20",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    if workspaces.is_empty() {
        return 0;
    }
    let Ok(rows) = crate::db::repos::list_workflows(pool).await else {
        return 0;
    };
    let cards: Vec<(String, String)> = rows
        .iter()
        .filter(|r| {
            r.session_id.is_empty()
                && r.source == "consolidated"
                && r.status == crate::agent::memory::turn_workflow::STATUS_QUALIFIED
        })
        .filter_map(|r| {
            let c: crate::agent::memory::turn_workflow::WorkflowCard =
                serde_json::from_str(&r.card_json).ok()?;
            if c.name.trim().is_empty() || c.steps.is_empty() {
                return None;
            }
            let steps: Vec<String> = c.steps.iter().take(4).cloned().collect();
            let text = format!("做法「{}」：{}", c.name.trim(), steps.join(" → "));
            Some((r.anchor_id.clone(), clip(&text, 220)))
        })
        .collect();
    if cards.is_empty() {
        return 0;
    }
    let mut n = 0usize;
    for ws in &workspaces {
        ensure_store(ws);
        let facts = list_facts(ws);
        let props = list_proposals(ws);
        for (anchor, text) in &cards {
            if facts.iter().any(|f| similar(&f.text, text) >= 0.55) {
                continue;
            }
            if props.iter().any(|p| p.text == *text) {
                continue;
            }
            if add_proposal(
                ws,
                "add",
                "rules",
                text,
                "",
                "离线整理：该做法已在多个会话复现（工作流卡晋升）",
                &format!("workflow:{anchor}"),
            )
            .is_some()
            {
                n += 1;
            }
        }
    }
    if n > 0 {
        tracing::info!(proposed = n, "长期记忆提案：复现工作流 → 待批准 add 提案");
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::memory::journal;

    fn probe(tag: &str) -> String {
        let ws = std::env::temp_dir().join(format!("real_facts_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ws);
        std::fs::create_dir_all(&ws).unwrap();
        ws.to_string_lossy().to_string()
    }

    #[test]
    fn legacy_md_migrates_to_facts_and_index() {
        let ws = probe("mig");
        std::fs::create_dir_all(journal::longterm_dir(&ws)).unwrap();
        std::fs::write(
            journal::longterm_path(&ws, "rules"),
            "# 用户约定\n\n（模板说明不该进事实）\n- 所有回复必须用中文，先给结论\n- 改完必须带验证证据\n",
        )
        .unwrap();
        std::fs::write(journal::longterm_path(&ws, "project"), "# 项目事实\n\n架构分层：UI 不认识 DAW\n").unwrap();
        let block = longterm_block(&ws, 3000);
        assert!(block.contains("memory.md"), "{block}");
        assert!(block.contains("所有回复必须用中文"), "{block}");
        assert!(block.contains("facts/"), "{block}");
        assert!(!block.contains("模板说明不该进事实"), "说明行不该进事实: {block}");
        let facts = list_facts(&ws);
        assert_eq!(facts.len(), 3, "{facts:?}");
        assert!(facts.iter().any(|f| f.kind == "rules"));
        assert!(facts.iter().any(|f| f.kind == "project"));
        // 旧文件原样保留
        assert!(journal::longterm_path(&ws, "rules").exists());
        // 幂等：再次 ensure 不新增
        let _ = ensure_store(&ws);
        assert_eq!(list_facts(&ws).len(), 3);
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn proposals_need_approval_and_apply() {
        let ws = probe("prop");
        // add 提案：批准前不落事实
        let p = add_proposal(&ws, "add", "rules", "构建一律用 npm run build 验证", "", "test", "unit").unwrap();
        assert!(list_facts(&ws).is_empty(), "提案未批准前不写入");
        // 重复提案去重
        assert!(add_proposal(&ws, "add", "rules", "构建一律用 npm run build 验证", "", "x", "unit").is_none());
        let applied = approve_proposal(&ws, &p.id).unwrap();
        assert_eq!(applied.op, "add");
        let facts = list_facts(&ws);
        assert_eq!(facts.len(), 1);
        assert!(facts[0].text.contains("npm run build"));
        assert!(list_proposals(&ws).is_empty());
        let fid = facts[0].id.clone();

        // merge 提案：批准后改写正文
        let m = add_proposal(&ws, "merge", "rules", "构建验证：npm run build + npm run guard", &fid, "", "unit").unwrap();
        approve_proposal(&ws, &m.id).unwrap();
        assert!(list_facts(&ws)[0].text.contains("guard"));

        // retire 提案：批准后移入 retired/
        let r = add_proposal(&ws, "retire", "rules", "", &fid, "过时", "unit").unwrap();
        reject_proposal(&ws, &r.id).unwrap();
        assert!(list_facts(&ws).len() == 1, "拒绝后不变");
        let r2 = add_proposal(&ws, "retire", "rules", "", &fid, "过时", "unit2").unwrap();
        approve_proposal(&ws, &r2.id).unwrap();
        assert!(list_facts(&ws).is_empty());
        assert!(journal::longterm_dir(&ws).join("retired").join(format!("{fid}.md")).exists());
        let _ = std::fs::remove_dir_all(&ws);
    }
}
