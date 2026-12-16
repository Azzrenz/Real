//! 设计记忆「外核」（exocortex）—— 项目级设计判决的结构化存储与提炼。
//!
//! 分层（与 agent/specs.rs 的程序性记忆、memories 表的情节记忆分开）：
//! - specs/summaries：*怎么评审*（程序性，按需加载，不随项目变）
//! - 本模块：*这个项目判过什么*（语义，随项目走，跨会话累积，人可读镜像）
//! - messages / memories：*这 100 轮发生过什么*（情节，只做检索与提炼素材）
//!
//! 人类可读镜像 `<workspace>/design-memory.md` 每次写入后重建：它保证"外核"不是黑盒，
//! 人能直接改、能进 git、换个 Agent 也能读。DB 是检索与统计的索引，文件是真相源的可视面。

use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};
use std::path::Path;

pub const MIRROR_FILE: &str = "design-memory.md";
/// 活跃卡片上限：超出后把"最久没被命中"的降级为 stale（不删除，保留可追溯）
pub const MAX_ACTIVE_CARDS: usize = 30;
const RULE_MAX_CHARS: usize = 200;
const FIELD_MAX_CHARS: usize = 300;

/// 一张设计判决卡。**每个字段都必须能被执行**，写不出来的就是还没想清楚，不许入库。
#[derive(Debug, Clone)]
pub struct Card {
    pub key: String,
    pub rule: String,
    pub because: String,
    pub applies_when: String,
    pub counter_example: String,
    pub evidence: String,
    pub status: String,
    pub hits: i64,
    pub updated_at: String,
}

fn row_to_card(r: &sqlx::sqlite::SqliteRow) -> Card {
    let g = |k: &str| r.try_get::<String, _>(k).unwrap_or_default();
    Card {
        key: g("key"),
        rule: g("rule"),
        because: g("because"),
        applies_when: g("applies_when"),
        counter_example: g("counter_example"),
        evidence: g("evidence"),
        status: g("status"),
        hits: r.try_get::<i64, _>("hits").unwrap_or(0),
        updated_at: g("updated_at"),
    }
}

/// FNV-1a（32 位）：稳定哈希，给中文判决生成可复现的短 key。
/// 不用 DefaultHasher —— 它不保证跨版本稳定，key 是要落库的身份。
fn fnv1a(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// 由判决文本派生稳定键：ASCII 前缀（人能看懂）+ 哈希（防同前缀冲突）。
pub fn derive_key(rule: &str) -> String {
    let slug: String = rule
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(24)
        .collect::<String>()
        .to_lowercase();
    let slug = if slug.is_empty() { "card".to_string() } else { slug };
    format!("{slug}-{:08x}", fnv1a(rule))
}

/// 写入纪律（纯函数，便于单测）：把"我觉得更好看"这类没信息量的句子挡在库外。
pub fn validate(rule: &str, because: &str, applies_when: &str, evidence: &str) -> Result<(), String> {
    let n = rule.trim().chars().count();
    if n < 6 {
        return Err("[DESIGN_CARD_TOO_VAGUE] 判决太短，写不出可执行动作。例：「卡片间距一律用 16px，不用 13px」".into());
    }
    if n > RULE_MAX_CHARS || rule.lines().count() > 2 {
        return Err("[DESIGN_CARD_TOO_LONG] 判决必须是一句话、不超过两行；拆成多张卡，不要写成小作文".into());
    }
    const VAGUE: &[&str] = &["我觉得", "感觉", "可能", "更好看", "更舒服", "高级感", "差不多"];
    if VAGUE.iter().any(|w| rule.contains(w)) {
        return Err("[DESIGN_CARD_VAGUE] 判决里含主观词，请改成可检查的事实（数值/状态/条件）".into());
    }
    for (name, v) in [("because", because), ("applies_when", applies_when), ("evidence", evidence)] {
        let trimmed = v.trim();
        if trimmed.chars().count() < 2 {
            return Err(format!("[DESIGN_CARD_MISSING_{name}] 缺 {name}：没有理由/适用条件/证据的判决会变成噪声，不许入库"));
        }
        if trimmed.chars().count() > FIELD_MAX_CHARS {
            return Err(format!("[DESIGN_CARD_LONG_{name}] {name} 过长，压到 {FIELD_MAX_CHARS} 字以内"));
        }
    }
    Ok(())
}

/// 工具层解析工作区：优先用后端注入的 `__workspace`，其次模型显式传的 `workspace`。
pub fn resolve_workspace(args: &Value) -> String {
    let raw = args
        .get("__workspace")
        .or_else(|| args.get("workspace"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if raw.is_empty() {
        return String::new();
    }
    // 与 memory::ensure_session_workspace 同一口径：工作区是**字符串作用域键**，
    // 解析层不做磁盘存在性判断（目录可能尚未创建/临时卸载）。脏值由上游卫生规则挡。
    crate::path::normalize_workspace(raw)
}

pub fn resolve_session(args: &Value) -> String {
    args.get("__session")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// 写入 / 覆盖一张卡。同 key 覆盖时把旧判决留进 history，不静默抹掉。
pub async fn upsert(
    pool: &SqlitePool,
    workspace: &str,
    session_id: &str,
    key: &str,
    rule: &str,
    because: &str,
    applies_when: &str,
    counter_example: &str,
    evidence: &str,
) -> Result<Card, String> {
    validate(rule, because, applies_when, evidence)?;
    let ts = crate::db::repos::now();
    let old_row = sqlx::query(
        "SELECT rule, because, updated_at FROM design_cards WHERE workspace=?1 AND key=?2",
    )
    .bind(workspace)
    .bind(key)
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("读取既有设计判决失败: {e}"))?;

    let history_line = match &old_row {
        Some(r) => {
            let old_rule = r.try_get::<String, _>("rule").unwrap_or_default();
            let old_because = r.try_get::<String, _>("because").unwrap_or_default();
            let old_ts = r.try_get::<String, _>("updated_at").unwrap_or_default();
            if old_rule.trim() != rule.trim() {
                format!("- 旧判决（{old_ts}）：{old_rule}｜因为：{old_because}\n")
            } else {
                String::new()
            }
        }
        None => String::new(),
    };

    sqlx::query(
        "INSERT INTO design_cards
           (workspace, key, rule, because, applies_when, counter_example, evidence,
            status, hits, session_id, history, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,'active',0,?8,'',?9,?9)
         ON CONFLICT(workspace,key) DO UPDATE SET
            rule=excluded.rule, because=excluded.because,
            applies_when=excluded.applies_when, counter_example=excluded.counter_example,
            evidence=excluded.evidence, status='active', session_id=excluded.session_id,
            history = CASE WHEN excluded.history='' AND ?10<>''
                           THEN ?10 || design_cards.history
                           ELSE design_cards.history END,
            updated_at=excluded.updated_at",
    )
    .bind(workspace)
    .bind(key)
    .bind(rule.trim())
    .bind(because.trim())
    .bind(applies_when.trim())
    .bind(counter_example.trim())
    .bind(evidence.trim())
    .bind(session_id)
    .bind(&ts)
    .bind(history_line)
    .execute(pool)
    .await
    .map_err(|e| format!("写入设计判决失败: {e}"))?;

    enforce_cap(pool, workspace).await;
    sync_mirror(pool, workspace).await;
    let card = get(pool, workspace, key).await?;
    Ok(card.unwrap_or(Card {
        key: key.to_string(),
        rule: rule.trim().to_string(),
        because: because.trim().to_string(),
        applies_when: applies_when.trim().to_string(),
        counter_example: counter_example.trim().to_string(),
        evidence: evidence.trim().to_string(),
        status: "active".into(),
        hits: 0,
        updated_at: ts,
    }))
}

pub async fn get(pool: &SqlitePool, workspace: &str, key: &str) -> Result<Option<Card>, String> {
    let row = sqlx::query("SELECT * FROM design_cards WHERE workspace=?1 AND key=?2")
        .bind(workspace)
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("读取设计判决失败: {e}"))?;
    Ok(row.as_ref().map(row_to_card))
}

/// 列活跃卡（**不加 hits**：每轮注入都会调它，把注入算成"被检索命中"会毁掉卫生判定）。
pub async fn list_active(pool: &SqlitePool, workspace: &str, limit: usize) -> Result<Vec<Card>, String> {
    let rows = sqlx::query(
        "SELECT * FROM design_cards WHERE workspace=?1 AND status='active'
         ORDER BY hits DESC, updated_at DESC LIMIT 200",
    )
    .bind(workspace)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("读取设计判决失败: {e}"))?;
    Ok(rows.iter().map(row_to_card).take(limit.clamp(1, 50)).collect())
}

/// 检索：卡少，全取回在 Rust 里打分，避免拼动态 SQL；命中的卡 +1 hits（卫生判定依据）。
pub async fn search(pool: &SqlitePool, workspace: &str, query: &str, limit: usize) -> Result<Vec<Card>, String> {
    let rows = list_active(pool, workspace, 200).await?;
    let mut cards: Vec<(i64, Card)> = rows
        .into_iter()
        .map(|c| {
            let score = score_card(&c, query);
            (score, c)
        })
        .collect();
    if !query.trim().is_empty() {
        cards.retain(|(s, _)| *s > 0);
        cards.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.hits.cmp(&a.1.hits)));
    }
    let picked: Vec<Card> = cards.into_iter().take(limit.clamp(1, 50)).map(|(_, c)| c).collect();
    for c in &picked {
        let _ = sqlx::query("UPDATE design_cards SET hits=hits+1 WHERE workspace=?1 AND key=?2")
            .bind(workspace)
            .bind(&c.key)
            .execute(pool)
            .await;
    }
    Ok(picked)
}

fn score_card(c: &Card, query: &str) -> i64 {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return 1;
    }
    let mut score = 0;
    for tok in q.split(|ch: char| ch.is_whitespace() || ch == ',' || ch == '，' || ch == '/') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        if c.rule.to_lowercase().contains(t) {
            score += 3;
        }
        if c.applies_when.to_lowercase().contains(t) {
            score += 2;
        }
        if c.because.to_lowercase().contains(t) || c.counter_example.to_lowercase().contains(t) {
            score += 1;
        }
        if c.evidence.to_lowercase().contains(t) {
            score += 1;
        }
    }
    score
}

/// 降级（不删除）：淘汰、被否、或长期没被命中。
pub async fn supersede(pool: &SqlitePool, workspace: &str, key: &str, reason: &str) -> Result<bool, String> {
    let res = sqlx::query(
        "UPDATE design_cards SET status='superseded', evidence = evidence || ?3
         WHERE workspace=?1 AND key=?2 AND status='active'",
    )
    .bind(workspace)
    .bind(key)
    .bind(format!("\n- 作废理由：{}", reason.trim()))
    .execute(pool)
    .await
    .map_err(|e| format!("作废设计判决失败: {e}"))?;
    sync_mirror(pool, workspace).await;
    Ok(res.rows_affected() > 0)
}

/// 活跃卡超上限 → 最久未被命中的降级为 stale（保留可追溯，控制注入体积）。
async fn enforce_cap(pool: &SqlitePool, workspace: &str) {
    let Ok(rows) = sqlx::query(
        "SELECT key FROM design_cards WHERE workspace=?1 AND status='active'
         ORDER BY hits ASC, updated_at ASC LIMIT 200",
    )
    .bind(workspace)
    .fetch_all(pool)
    .await
    else {
        return;
    };
    if rows.len() <= MAX_ACTIVE_CARDS {
        return;
    }
    for r in rows.iter().take(rows.len() - MAX_ACTIVE_CARDS) {
        let key = r.try_get::<String, _>("key").unwrap_or_default();
        let _ = sqlx::query(
            "UPDATE design_cards SET status='stale' WHERE workspace=?1 AND key=?2 AND status='active'",
        )
        .bind(workspace)
        .bind(key)
        .execute(pool)
        .await;
    }
}

/// 注入用的紧凑快照（每轮都有，但只占几百字符）。
pub async fn render_for_prompt(pool: &SqlitePool, workspace: &str, limit: usize) -> String {
    if workspace.is_empty() {
        return String::new();
    }
    let Ok(cards) = list_active(pool, workspace, limit).await else {
        return String::new();
    };
    if cards.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "【项目设计判决·外核】（本项目此前定下的规则，改 UI 前必读；要违反须先说明并征得用户同意）\n",
    );
    for c in &cards {
        let ce = if c.counter_example.trim().is_empty() {
            String::new()
        } else {
            format!("｜反例：{}", crate::agent::plan::truncate(&c.counter_example, 80))
        };
        out.push_str(&format!(
            "- [{}] {}｜因为：{}｜适用：{}{}\n",
            c.key,
            crate::agent::plan::truncate(&c.rule, RULE_MAX_CHARS),
            crate::agent::plan::truncate(&c.because, 100),
            crate::agent::plan::truncate(&c.applies_when, 100),
            ce
        ));
    }
    out.push_str("（更新：design_memory_write；检索：design_memory_search；从历史提炼：design_memory_distill）\n");
    crate::agent::memory::turn_log::isolate_literals(&out)
}

/// 重建项目内 `design-memory.md`：人可读、可进 git、别的 Agent 也能读。
pub async fn sync_mirror(pool: &SqlitePool, workspace: &str) {
    if !crate::agent::memory::project_registry::is_usable_workspace(workspace) {
        return;
    }
    let all = sqlx::query(
        "SELECT * FROM design_cards WHERE workspace=?1
         ORDER BY CASE status WHEN 'active' THEN 0 WHEN 'stale' THEN 1 ELSE 2 END,
                  hits DESC, updated_at DESC LIMIT 200",
    )
    .bind(workspace)
    .fetch_all(pool)
    .await;
    let Ok(rows) = all else { return; };
    let mut md = String::from(
        "# 设计记忆（外核快照 / 自动生成，勿手改结构）\n\n\
         本文件是项目设计判决的**人可读镜像**。真相源是 Real 的 `design_cards` 表；\n\
         每次 `design_memory_write` / `design_memory_supersede` 后自动重建。\n\n\
         卡片字段：判决 / 因为 / 适用条件 / 反例 / 证据 / 状态 / 命中次数。\n\
         写入纪律：一条判决一句话、必须带理由、适用条件和证据；被否或过时的标为 superseded / stale，不删除。\n\n",
    );
    md.push_str("| 状态 | 键 | 判决 | 因为 | 适用条件 | 反例 | 证据 | 命中 |\n");
    md.push_str("|---|---|---|---|---|---|---|---|\n");
    for r in &rows {
        let c = row_to_card(r);
        let esc = |s: &str| s.replace('|', "\\|").replace('\n', " ");
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            c.status,
            esc(&c.key),
            esc(&c.rule),
            esc(&c.because),
            esc(&c.applies_when),
            esc(&c.counter_example),
            esc(&c.evidence),
            c.hits
        ));
        if !r.try_get::<String, _>("history").unwrap_or_default().is_empty() {
            md.push_str(&format!(
                "\n<details><summary>{} 的历史</summary>\n\n{}\n</details>\n",
                c.key,
                r.try_get::<String, _>("history").unwrap_or_default()
            ));
        }
    }
    if rows.is_empty() {
        md.push_str("\n_还没有设计判决。做完一个界面、用户给了明确反馈后，用 `design_memory_distill` 提炼。_\n");
    }
    let p = Path::new(workspace).join(MIRROR_FILE);
    if let Err(e) = std::fs::write(&p, md) {
        tracing::warn!(path = %p.display(), error = %e, "设计记忆镜像写入失败（DB 已写入，不影响功能）");
    }
}

// ── 提炼：从情节记忆里捞出「值得变成判决」的信号，产出素材包，不直接落库 ──

const REJECT_WORDS: &[&str] = &[
    "不要", "别用", "不行", "不对", "改回", "撤销", "退回", "重做", "否决", "太挤", "太乱",
    "太花", "不好看", "不协调", "字太小", "太密", "别加", "不要这个", "删掉",
];
const ACCEPT_WORDS: &[&str] = &[
    "定稿", "就用", "通过", "照这个", "保留", "确认", "这个版本", "可以对", "ok", "就是它",
];
const DESIGN_WORDS: &[&str] = &[
    "间距", "留白", "字号", "字阶", "字体", "配色", "颜色", "按钮", "卡片", "栅格", "对齐",
    "层级", "排版", "布局", "圆角", "阴影", "状态", "溢出", "对比度", "图标", "表格", "侧栏",
    "响应式", "ui", "css", "layout", "spacing", "padding", "margin",
];

fn signal_of(text: &str) -> Option<(&'static str, i32)> {
    let lower = text.to_lowercase();
    let design = DESIGN_WORDS.iter().any(|w| lower.contains(w));
    if REJECT_WORDS.iter().any(|w| text.contains(w)) {
        return Some(("reject", if design { 3 } else { 1 }));
    }
    if ACCEPT_WORDS.iter().any(|w| lower.contains(w)) {
        return Some(("accept", if design { 3 } else { 1 }));
    }
    if design {
        return Some(("topic", 1));
    }
    None
}

/// 从 messages 里取展示文本；item_json 里的 input_text 优先（历史重建零失真那份）。
fn text_of(content: &str, item_json: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(item_json) {
        let mut s = String::new();
        if let Some(arr) = v.get("content").and_then(|x| x.as_array()) {
            for p in arr {
                if let Some(t) = p.get("text").and_then(|x| x.as_str()) {
                    s.push_str(t);
                    s.push(' ');
                }
            }
        }
        if !s.trim().is_empty() {
            return s;
        }
    }
    content.to_string()
}

/// 提炼素材包：只挑出"带设计信号"的原话片段 + 轮次证据，交给模型判成卡片。
/// **不自动落库**——判决需要理解语境，规则提取做不到，硬写只会污染外核。
pub async fn distill(
    pool: &SqlitePool,
    workspace: &str,
    session_id: &str,
    turns: usize,
) -> Result<Value, String> {
    let n = turns.clamp(1, 200) as i64;
    let rows = sqlx::query(
        "SELECT role, content, item_json, created_at FROM messages
         WHERE session_id=?1 AND role IN ('user','assistant')
         ORDER BY created_at DESC, rowid DESC LIMIT ?2",
    )
    .bind(session_id)
    .bind(n)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("读取会话历史失败: {e}"))?;

    let mut signals: Vec<(i32, Value)> = Vec::new();
    let total = rows.len();
    for (i, r) in rows.iter().rev().enumerate() {
        let role = r.try_get::<String, _>("role").unwrap_or_default();
        let content = r.try_get::<String, _>("content").unwrap_or_default();
        let item = r.try_get::<String, _>("item_json").unwrap_or_default();
        let text = text_of(&content, &item);
        // 用户原话权重更高：他否掉的、他定稿的，才是真判决
        let bonus = if role == "user" { 2 } else { 0 };
        for line in text.split(|c| c == '\n' || c == '。' || c == '；') {
            let line = line.trim();
            if line.chars().count() < 6 {
                continue;
            }
            if let Some((kind, score)) = signal_of(line) {
                let excerpt: String = line.chars().take(180).collect();
                signals.push((
                    score + bonus,
                    json!({
                        "kind": kind,
                        "round": i + 1,
                        "role": role,
                        "excerpt": excerpt,
                        "evidence": format!("第{}轮·{}：{}", i + 1, role, excerpt.chars().take(40).collect::<String>())
                    }),
                ));
            }
        }
    }
    signals.sort_by(|a, b| b.0.cmp(&a.0));
    let mut picked: Vec<Value> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (_, s) in signals {
        let e = s.get("excerpt").and_then(|x| x.as_str()).unwrap_or("");
        let sig: String = e.chars().take(24).collect();
        if !seen.insert(sig) {
            continue;
        }
        picked.push(s);
        if picked.len() >= 9 {
            break;
        }
    }
    let existing = list_active(pool, workspace, 50).await.unwrap_or_default();
    Ok(json!({
        "workspace": workspace,
        "scanned_messages": total,
        "signals": picked,
        "existing_cards": existing.iter().map(|c| json!({"key": c.key, "rule": c.rule})).collect::<Vec<_>>(),
        "instruction": "把 signals 里真正构成「判决」的，用 design_memory_write 写成卡片：\
            一条一句话、必须带 because（为什么）、applies_when（适用条件）、evidence（原话/文件:行）。\
            reject 类优先（用户否掉的就是硬约束）；accept 类写「保留什么」；topic 类只是话题，别写成规则。\
            最多 9 条；existing_cards 里已有的不要重复，要改就同 key 覆盖。\
            写不出来的信号直接丢掉——宁可少，不要往记忆里灌噪声。"
    }))
}

#[cfg(test)]
#[path = "exocortex_tests.rs"]
mod exocortex_tests;
