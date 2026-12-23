//! 回合摘要：回合结束把原文压成结构化摘要卡；历史装配把窗口外回合替换为卡（最近 K 回合保留原文），
//! 并支持二级阶段卡（相邻 N 张旧卡合并，旧卡原文包照写，按需 read）。
//!
//! 经验（缓存 / 幂等）：卡片渲染必须逐字节稳定（不写时间戳、原文包路径按 anchor 固定），否则每轮重建会让前缀缓存全部失效。
//! 经验（并行数组 / 下标）：splice 时同时维护 items / item_ids / item_orig；有多个替换时先从后往前规划，避免下标位移。
//! 经验（有界 / 降级）：摘要链会越积越长，按 N 张合并阶段卡；无卡回合保持原文，缺向量/缺模型都能安全降级。

use crate::model::types::{InputItem, ResponsesRequest};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// 蒸馏开关（默认开；`REAL_TURN_DIGEST=0` 关）
pub fn enabled() -> bool {
    !matches!(
        std::env::var("REAL_TURN_DIGEST").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

/// 回合摘要化的「够大就滚」门槛（tokens；env `REAL_DIGEST_GATE_TOKENS`，默认 120000；0=关）。
/// 语义：不必等冷缓存 / 发送安全线（262K）——上下文大到这个量级就值得把窗口外旧回合压成摘要卡
/// （有界窗口 = 摘要链 + 最近 K 轮原文；摘要链 append-only、卡文本逐字节稳定，仍保前缀可命中）。
pub fn gate_tokens() -> i64 {
    std::env::var("REAL_DIGEST_GATE_TOKENS")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(120_000)
}

pub fn gate_due(input_tokens: i64) -> bool {
    let gt = gate_tokens();
    gt > 0 && input_tokens > 0 && input_tokens >= gt
}

/// 保留原文的最近回合数（有界回放窗口；env `REAL_DIGEST_KEEP_TURNS`，默认 2）
pub fn keep_turns() -> usize {
    std::env::var("REAL_DIGEST_KEEP_TURNS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .map(|n| n.min(50))
        .unwrap_or(2)
}

/// 是否无视改写闸门、每轮都做回合摘要化（env `REAL_DIGEST_ALWAYS=1`；默认关）：
/// 默认只在「冷缓存 / 越发送安全线」时压缩（＝既有前缀缓存纪律）；开启后窗口每轮滚动，
/// 用有界小窗口换「每轮一次有界 miss」—— 延迟降、前缀命中率降，按实测取舍。
pub fn always_on() -> bool {
    matches!(
        std::env::var("REAL_DIGEST_ALWAYS").ok().as_deref(),
        Some("1") | Some("on") | Some("true")
    )
}

/// 蒸馏喂料的字符上限（env `REAL_DIGEST_MATERIAL_CHARS`，默认 8000）
fn material_cap() -> usize {
    std::env::var("REAL_DIGEST_MATERIAL_CHARS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(8000)
}

/// 二级摘要（阶段汇总）：每章合并多少张回合卡（env `REAL_CHAPTER_TURNS`，默认 4）
fn chapter_turns() -> usize {
    std::env::var("REAL_CHAPTER_TURNS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .map(|n| n.clamp(2, 12))
        .unwrap_or(4)
}

const CHAPTER_SYSTEM: &str = r#"你是「阶段汇总器」。把给你的若干张连续回合摘要卡合并成一张**阶段摘要卡**（合并同类项：这阶段一起在做什么、做成了什么、留下什么）。
只输出 JSON（不要代码块、不要多余文字）：
{"goal":"这个阶段的总目标（一句话）","did":["阶段内做成的事，最多5条"],"result":"阶段结论/产物（一两句）","files":["涉及的关键文件，最多6个"],"open":["阶段结束仍挂着的未决事项，最多3条"],"next":"阶段后的下一步（可空）"}
硬规则：只写卡里出现的事实，不编造；没有的字段用空串或空数组；每条 ≤60 字。"#;

const CHAPTER_HEADER: &str = "【阶段摘要卡 · 二级汇总";

const SYSTEM: &str = r#"你是「读侧蒸馏器」。把给你的一段工作记录（用户诉求、助手动作、工具回执）压成一张结构化摘要卡，供后续只读摘要、不重读原文的写侧模型使用。
只输出 JSON（不要代码块、不要多余文字）：
{"goal":"用户要什么（一句话）","did":["做过的事，最多4条"],"result":"结论/产物（一两句）","files":["改动或关键涉及的文件路径，最多6个"],"open":["未决/待办，最多3条"],"next":"下一步建议（可空）"}
硬规则：只写记录里出现的事实，不编造；没有的字段用空串或空数组；每条 ≤60 字。"#;

/// 摘要卡结构（落库为 JSON）
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DigestCard {
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub did: Vec<String>,
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub open: Vec<String>,
    #[serde(default)]
    pub next: String,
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

fn norm_list(list: Vec<String>, max_items: usize, each: usize) -> Vec<String> {
    list.into_iter()
        .map(|x| clip(&x, each))
        .filter(|x| !x.is_empty())
        .take(max_items)
        .collect()
}

fn normalize(mut c: DigestCard) -> DigestCard {
    c.goal = clip(&c.goal, 200);
    c.result = clip(&c.result, 300);
    c.next = clip(&c.next, 160);
    c.did = norm_list(c.did, 5, 120);
    c.files = norm_list(c.files, 6, 160);
    c.open = norm_list(c.open, 4, 120);
    c
}

/// 解析模型输出（容忍代码块/前后废话，只取最外层 `{..}`）。
pub(crate) fn parse_card(raw: &str) -> Option<DigestCard> {
    let t = raw.trim();
    let a = t.find('{')?;
    let b = t.rfind('}')?;
    if b <= a {
        return None;
    }
    let c: DigestCard = serde_json::from_str(&t[a..=b]).ok()?;
    let c = normalize(c);
    if c.goal.is_empty() && c.result.is_empty() && c.did.is_empty() {
        return None;
    }
    Some(c)
}

/// 摘要卡的文本形态（进历史 `items` 的那条 user 消息）。
pub(crate) fn render_card(c: &DigestCard, pack: Option<&str>) -> String {
    let mut out =
        String::from("【回合摘要卡 · 读侧蒸馏】（旧回合原文已压缩为摘要；细节不足时 read 原文包）");
    if !c.goal.is_empty() {
        out.push_str(&format!("\n诉求：{}", c.goal));
    }
    if !c.did.is_empty() {
        out.push_str(&format!("\n做过：{}", c.did.join("；")));
    }
    if !c.result.is_empty() {
        out.push_str(&format!("\n结论：{}", c.result));
    }
    if !c.files.is_empty() {
        out.push_str(&format!("\n文件：{}", c.files.join("、")));
    }
    if !c.open.is_empty() {
        out.push_str(&format!("\n未决：{}", c.open.join("；")));
    }
    if !c.next.is_empty() {
        out.push_str(&format!("\n下一步：{}", c.next));
    }
    if let Some(p) = pack {
        out.push_str(&format!(
            "\n原文包：{p}（摘要不够用时 read 它取全文，勿凭记忆猜）"
        ));
    }
    out
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

fn is_interjection_row(m: &crate::db::repos::MessageRow) -> bool {
    m.item_json
        .as_deref()
        .and_then(|j| serde_json::from_str::<Value>(j).ok())
        .and_then(|v| v.get("interjection").and_then(|x| x.as_bool()))
        .unwrap_or(false)
}

/// 把本回合消息压成喂料文本（截断；只给读侧蒸馏用）。
pub(crate) fn build_material(rows: &[crate::db::repos::MessageRow], cap: usize) -> String {
    let mut out = String::new();
    for (i, m) in rows.iter().enumerate() {
        let body = m.content.trim();
        if body.is_empty() {
            continue;
        }
        let line = match m.role.as_str() {
            "user" if i == 0 => format!("用户：{}", clip(body, 600)),
            "user" if is_interjection_row(m) => format!("用户插话：{}", clip(body, 400)),
            "user" => format!("用户：{}", clip(body, 400)),
            "assistant" => format!("助手：{}", clip(body, 500)),
            "tool" => format!("工具回执：{}", clip(body, 240)),
            _ => continue,
        };
        if out.chars().count() + line.chars().count() + 1 > cap {
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out.trim_end().to_string()
}

fn fallback_card(rows: &[crate::db::repos::MessageRow]) -> DigestCard {
    let goal = rows
        .iter()
        .find(|m| m.role == "user" && !is_interjection_row(m))
        .map(|m| clip(&m.content, 140))
        .unwrap_or_default();
    let result = rows
        .iter()
        .rev()
        .find(|m| m.role == "assistant" && !m.content.trim().is_empty())
        .map(|m| clip(&m.content, 260))
        .unwrap_or_default();
    DigestCard {
        goal,
        result,
        ..Default::default()
    }
}

/// 廉价模型熔断截止时间（Unix 秒）：失败后 10 分钟内直接走主模型兜底，不再每回合白等 429
static CHEAP_DOWN_UNTIL: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 回合结束调用（后台 spawn，不阻塞主路径）：蒸馏本回合 → 落库。
pub async fn on_turn_end(state: &AppState, session_id: &str) {
    if !enabled() {
        return;
    }
    let Ok(rows) = crate::db::repos::list_messages(&state.pool, session_id).await else {
        return;
    };
    let Some(pos) = rows
        .iter()
        .rposition(|m| m.role == "user" && !is_interjection_row(m))
    else {
        return;
    };
    let anchor = rows[pos].id.clone();
    let material = build_material(&rows[pos..], material_cap());
    if material.is_empty() {
        return;
    }
    let hash = fnv1a_hex(material.as_bytes());

    // 三态：同哈希 = Reuse（零调用）
    let existing = crate::db::repos::get_turn_digest(&state.pool, session_id, &anchor)
        .await
        .ok()
        .flatten();
    if let Some(r) = &existing {
        if r.source_hash == hash {
            return;
        }
    }
    let mode = if existing.is_some() { "reindex" } else { "full" };

    let main = state.effective_model(session_id).await;
    let model = match std::env::var("REAL_ENCODER_MODEL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        // 云端短任务默认走主模型；仅显式覆盖（REAL_AUX_MODEL）时另指一个云端模型
        Some(m) => m,
        None => {
            let s = state.settings.read().await;
            crate::config::settings::cheap_model(&s, &main)
        }
    };
    let req = ResponsesRequest::builder(&model)
        .instructions(SYSTEM.to_string())
        .input(vec![InputItem::user_message(&material)])
        .temperature(0.1)
        .reasoning_effort("none")
        .max_output_tokens(600)
        .user(session_id)
        .build();
    let cheap_skipped =
        model != main && now_secs() < CHEAP_DOWN_UNTIL.load(std::sync::atomic::Ordering::Relaxed);
    let mut used_model = model.clone();
    let mut card = None;
    if !cheap_skipped {
        match state.llm.stream_complete(&req).await {
            Ok(r) => card = parse_card(&r.output_text),
            Err(e) => {
                tracing::warn!(session = %session_id, model = %model, error = %e, "回合摘要卡：读侧蒸馏调用失败");
                if model != main {
                    CHEAP_DOWN_UNTIL.store(now_secs() + 600, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
    }
    // 廉价模型不可用（余额不足 429 / 无 key 等）→ 用主模型兜底蒸馏一次：
    // 读侧仍只产卡（≤600 token、不进主对话），比退化成首句+末答的模板卡强得多。
    if card.is_none() && model != main {
        let req_main = ResponsesRequest::builder(&main)
            .instructions(SYSTEM.to_string())
            .input(vec![InputItem::user_message(&material)])
            .temperature(0.1)
            .reasoning_effort("none")
            .max_output_tokens(600)
            .user(session_id)
            .build();
        match state.llm.stream_complete(&req_main).await {
            Ok(r) => {
                card = parse_card(&r.output_text);
                if card.is_some() {
                    used_model = main.clone();
                    tracing::info!(session = %session_id, fallback_model = %main, "回合摘要卡：廉价模型失败，已用主模型兜底蒸馏");
                }
            }
            Err(e) => tracing::warn!(session = %session_id, model = %main, error = %e, "回合摘要卡：主模型兜底蒸馏也失败"),
        }
    }
    let card = match card {
        Some(c) => c,
        None => {
            used_model.clear(); // 模板兜底卡不归属任何模型（model 留空，便于区分真蒸馏/兜底）
            fallback_card(&rows[pos..])
        }
    };
    let Ok(card_json) = serde_json::to_string(&card) else {
        return;
    };
    match crate::db::repos::upsert_turn_digest(
        &state.pool,
        session_id,
        &anchor,
        &hash,
        &card_json,
        &used_model,
    )
    .await
    {
        Ok(()) => tracing::info!(
            session = %session_id,
            mode,
            model = %used_model,
            fallback = used_model.is_empty(),
            "回合摘要卡已落库（读侧蒸馏）"
        ),
        Err(e) => tracing::warn!(session = %session_id, error = %e, "回合摘要卡落库失败"),
    }
    // 二级摘要：连续多张旧回合卡攒够一章 → 阶段汇总卡（阶段摘要）
    maybe_build_chapter(state, session_id).await;
}

/// 上轮未决事项（摘要卡 open / next 的消费端）：取最近一张回合摘要卡；
/// open 与 next 都空 → None（没挂着的事就不打扰）。
pub async fn pending_open(pool: &sqlx::SqlitePool, session_id: &str) -> Option<String> {
    let rows = crate::db::repos::list_turn_digests(pool, session_id).await.ok()?;
    let last = rows.last()?;
    let c: DigestCard = serde_json::from_str(&last.card_json).ok()?;
    if c.open.is_empty() && c.next.trim().is_empty() {
        return None;
    }
    let mut out = String::from("【上轮未决事项】（来自上一回合摘要卡：先确认是否还挂着，已解决就忽略）");
    if !c.open.is_empty() {
        out.push_str(&format!("\n未决：{}", c.open.join("；")));
    }
    if !c.next.trim().is_empty() {
        out.push_str(&format!("\n下一步：{}", c.next.trim()));
    }
    Some(out)
}

/// 这条 item 是不是读侧摘要卡（回合摘要化替换产物）：
/// 发送前硬顶裁剪时摘要卡是旧回合的唯一索引，不能被当旧回合一起裁掉。
pub fn is_digest_card(it: &InputItem) -> bool {
    let InputItem::Message { role, content, .. } = it else {
        return false;
    };
    if role != "user" {
        return false;
    }
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|b| b.get("text").and_then(|x| x.as_str()))
            .collect::<Vec<_>>()
            .join(""),
        _ => return false,
    };
    text.trim_start().starts_with("【回合摘要卡 · 读侧蒸馏】")
}

/// 装配期读侧：本会话全部摘要卡（anchor_id → 卡）。
pub(crate) async fn load_cards(
    pool: &sqlx::SqlitePool,
    session_id: &str,
) -> HashMap<String, DigestCard> {
    crate::db::repos::list_turn_digests(pool, session_id)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            serde_json::from_str::<DigestCard>(&r.card_json)
                .ok()
                .map(|c| (r.anchor_id, c))
        })
        .collect()
}

/// 原文包路径：按 anchor 固定（**不**走时间戳）——卡文本要逐字节稳定，否则每轮重建都破前缀缓存。
fn pack_path(session_id: &str, anchor_id: &str) -> std::path::PathBuf {
    crate::mcp::spill::spill_dir(session_id).join(format!("turn-{anchor_id}.json"))
}

fn write_pack(path: &std::path::Path, seq: usize, span: &[InputItem]) -> Option<String> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let body = serde_json::json!({
        "任务": seq,
        "说明": "该回合摘要卡对应的原文（诉求 / 回答 / 工具调用与回执）。摘要不够用时 read 本文件取全文，勿凭记忆猜。",
        "items": serde_json::to_value(span).unwrap_or(Value::Null),
    })
    .to_string();
    match std::fs::write(path, body.as_bytes()) {
        Ok(_) => Some(path.display().to_string()),
        Err(e) => {
            tracing::debug!(error = %e, "回合原文包写入失败（摘要卡不带指针）");
            None
        }
    }
}

/// 阶段摘要卡文本（带 chapter_id 标记，重建时可识别已折叠；逐字节稳定）。
pub(crate) fn render_chapter(c: &DigestCard, chapter_id: &str, covers: usize) -> String {
    let mut out = format!(
        "{CHAPTER_HEADER}〔{chapter_id}〕】（{covers} 张回合摘要已合并；细节 read 各回合的 turn-<anchor>.json）"
    );
    if !c.goal.is_empty() {
        out.push_str(&format!("\n诉求：{}", c.goal));
    }
    if !c.did.is_empty() {
        out.push_str(&format!("\n做过：{}", c.did.join("；")));
    }
    if !c.result.is_empty() {
        out.push_str(&format!("\n结论：{}", c.result));
    }
    if !c.files.is_empty() {
        out.push_str(&format!("\n文件：{}", c.files.join("、")));
    }
    if !c.open.is_empty() {
        out.push_str(&format!("\n未决：{}", c.open.join("；")));
    }
    if !c.next.is_empty() {
        out.push_str(&format!("\n下一步：{}", c.next));
    }
    out
}

/// 取 InputItem 的纯文本（Message 的 string / blocks[].text）。
fn item_text(it: &InputItem) -> Option<String> {
    let InputItem::Message { role, content, .. } = it else {
        return None;
    };
    if role != "user" {
        return None;
    }
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => Some(
            a.iter()
                .filter_map(|b| b.get("text").and_then(|x| x.as_str()))
                .collect::<Vec<_>>()
                .join(""),
        ),
        _ => None,
    }
}

/// 从已折叠的卡文本里取 chapter_id（`〔chap-xxxx〕`）。
fn chapter_id_in(text: &str) -> Option<String> {
    let a = text.find('〔')? + '〔'.len_utf8();
    let b = text[a..].find('〕')? + a;
    Some(text[a..b].to_string())
}

/// 从摘要卡文本里取原文包对应的 anchor（`turn-<anchor>.json`）。
fn anchor_in_pack_text(text: &str) -> Option<String> {
    let i = text.find("turn-")? + "turn-".len();
    let j = text[i..].find(".json")? + i;
    let a = &text[i..j];
    if a.is_empty() || a.len() > 80 || a.contains(['/', '\\', ' ']) {
        None
    } else {
        Some(a.to_string())
    }
}

/// 取某会话的阶段卡（history 装配用）：(chapter_id, covers, card)。
pub(crate) async fn load_chapters(
    pool: &sqlx::SqlitePool,
    session_id: &str,
) -> Vec<(String, Vec<String>, DigestCard)> {
    crate::db::repos::list_chapters(pool, session_id)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            let covers: Vec<String> = serde_json::from_str(&r.covers_json).ok()?;
            let card: DigestCard = serde_json::from_str(&r.card_json).ok()?;
            Some((r.chapter_id, covers, card))
        })
        .collect()
}

/// 拉开稿：阶段卡落库（合并连续 N 张未覆盖的旧回合卡；cheap→主模型兜底；失败用确定性并集卡）。
async fn maybe_build_chapter(state: &AppState, session_id: &str) {
    let Ok(rows) = crate::db::repos::list_turn_digests(&state.pool, session_id).await else {
        return;
    };
    let keep = keep_turns();
    if rows.len() <= keep + 1 {
        return;
    }
    let existing = load_chapters(&state.pool, session_id).await;
    let covered: HashSet<String> = existing
        .iter()
        .flat_map(|(_, cov, _)| cov.iter().cloned())
        .collect();
    let cutoff = rows.len().saturating_sub(keep);
    let mut un: Vec<(String, DigestCard)> = Vec::new();
    for r in &rows[..cutoff] {
        if covered.contains(&r.anchor_id) {
            continue;
        }
        if let Ok(c) = serde_json::from_str::<DigestCard>(&r.card_json) {
            un.push((r.anchor_id.clone(), c));
        }
    }
    let n = chapter_turns();
    if un.len() < n {
        return;
    }
    let chunk = &un[..n];
    let chapter_id = format!("chap-{}", &fnv1a_hex(chunk[0].0.as_bytes())[..12]);
    if existing.iter().any(|(id, _, _)| id == &chapter_id) {
        return;
    }
    let mut material = String::from("以下是连续的回合摘要卡，请合并成一张阶段摘要卡：\n");
    for (i, (a, c)) in chunk.iter().enumerate() {
        material.push_str(&format!("\n## 回合{}（anchor={}）\n{}\n", i + 1, a, render_card(c, None)));
    }
    let main = state.effective_model(session_id).await;
    let model = {
        let st = state.settings.read().await;
        crate::config::settings::cheap_model(&st, &main)
    };
    let req = ResponsesRequest::builder(&model)
        .instructions(CHAPTER_SYSTEM.to_string())
        .input(vec![InputItem::user_message(&material)])
        .temperature(0.1)
        .reasoning_effort("none")
        .max_output_tokens(700)
        .user(session_id)
        .build();
    let card = match state.llm.stream_complete(&req).await {
        Ok(r) => parse_card(&r.output_text),
        Err(e) => {
            tracing::warn!(session = %session_id, error = %e, "阶段摘要卡：蒸馏调用失败，用确定性并集卡");
            None
        }
    }
    .unwrap_or_else(|| merge_digest_cards(chunk.iter().map(|(_, c)| c.clone()).collect()));
    let Ok(card_json) = serde_json::to_string(&card) else {
        return;
    };
    let covers: Vec<String> = chunk.iter().map(|(a, _)| a.clone()).collect();
    let Ok(covers_json) = serde_json::to_string(&covers) else {
        return;
    };
    let hash = fnv1a_hex(material.as_bytes());
    match crate::db::repos::upsert_chapter(
        &state.pool,
        session_id,
        &chapter_id,
        &covers_json,
        &card_json,
        &hash,
        &model,
    )
    .await
    {
        Ok(()) => tracing::info!(
            session = %session_id,
            chapter = %chapter_id,
            covers = covers.len(),
            "阶段摘要卡已落库（二级汇总）"
        ),
        Err(e) => tracing::warn!(session = %session_id, error = %e, "阶段摘要卡落库失败"),
    }
}

/// 确定性兜底并集：把多张回合卡合并（模型失败时也不丢信息）。
pub(crate) fn merge_digest_cards(cards: Vec<DigestCard>) -> DigestCard {
    let mut out = DigestCard::default();
    for c in &cards {
        if out.goal.is_empty() && !c.goal.is_empty() {
            out.goal = c.goal.clone();
        } else if !c.goal.is_empty() && !out.goal.contains(&c.goal) && out.goal.chars().count() < 150 {
            out.goal.push_str("；");
            out.goal.push_str(&c.goal);
        }
        for d in &c.did {
            if !out.did.iter().any(|x| x == d) {
                out.did.push(d.clone());
            }
        }
        if !c.result.is_empty() {
            out.result = c.result.clone();
        }
        for f in &c.files {
            if !out.files.iter().any(|x| x == f) {
                out.files.push(f.clone());
            }
        }
        if !c.open.is_empty() {
            out.open = c.open.clone();
        }
        if !c.next.is_empty() {
            out.next = c.next.clone();
        }
    }
    normalize(out)
}

/// 回合摘要化（写侧窗口化 + 读侧复用）：把窗口外回合的原文段替换为一张摘要卡。
///
/// - `keep_turns`：最近多少个回合保留原文（有界回放窗口）
/// - 仅有摘要卡的回合会被替换；无卡的回合保持原文（安全降级）
/// - 被替换回合的原文落盘为 `turn-<anchor>.json`（摘要卡带指针，可回取）
/// - 平行数组 `item_ids` / `item_orig` 同步 splice（保证后续 `persist_rewrites` 对齐）
#[cfg(test)]
pub(crate) fn rollup_history(
    items: &mut Vec<InputItem>,
    item_ids: &mut Vec<Option<String>>,
    item_orig: &mut Vec<String>,
    interjection_ids: &HashSet<String>,
    cards: &HashMap<String, DigestCard>,
    keep_turns: usize,
    session_id: &str,
) -> usize {
    rollup_history_with_chapters(
        items,
        item_ids,
        item_orig,
        interjection_ids,
        cards,
        keep_turns,
        session_id,
        &[],
    )
}

/// 带阶段卡的回合摘要化：被阶段卡覆盖的回合按章折成一张阶段卡（各回合原文包照写）。
/// 经验（幂等 / 下标）：先折叠已落库的回合卡、再规划原回合替换；全部从后往前 splice，平行数组同步。
#[allow(clippy::too_many_arguments)]
pub(crate) fn rollup_history_with_chapters(
    items: &mut Vec<InputItem>,
    item_ids: &mut Vec<Option<String>>,
    item_orig: &mut Vec<String>,
    interjection_ids: &HashSet<String>,
    cards: &HashMap<String, DigestCard>,
    keep_turns: usize,
    session_id: &str,
    chapters: &[(String, Vec<String>, DigestCard)],
) -> usize {
    if cards.is_empty() || items.is_empty() {
        return 0;
    }
    // 阶段归属：anchor → (chapter_id, 阶段卡)
    let mut chap_of: HashMap<&str, (&str, &DigestCard)> = HashMap::new();
    for (cid, covers, card) in chapters {
        for a in covers {
            chap_of.insert(a.as_str(), (cid.as_str(), card));
        }
    }
    // 已折叠的阶段卡（重建时已持久化的）——不再重复折叠
    let mut emitted: HashSet<String> = HashSet::new();
    for it in items.iter() {
        if let Some(t) = item_text(it) {
            if t.trim_start().starts_with(CHAPTER_HEADER) {
                if let Some(cid) = chapter_id_in(&t) {
                    emitted.insert(cid);
                }
            }
        }
    }
    // 先折叠历史里已经落成「回合摘要卡」的消息（item_ids=None）——连续同章的一段折成一张阶段卡
    if !chap_of.is_empty() {
        let mut idx = 0usize;
        while idx < items.len() {
            let Some(t) = item_text(&items[idx]) else {
                idx += 1;
                continue;
            };
            if t.trim_start().starts_with(CHAPTER_HEADER) || !is_digest_card(&items[idx]) {
                idx += 1;
                continue;
            }
            let Some(anchor) = anchor_in_pack_text(&t) else {
                idx += 1;
                continue;
            };
            let Some((cid, ccard)) = chap_of.get(anchor.as_str()).copied() else {
                idx += 1;
                continue;
            };
            if emitted.contains(cid) {
                idx += 1;
                continue;
            }
            // 向后找连续同章的回合摘要卡
            let mut last = idx;
            let mut j = idx + 1;
            let mut covers = 1usize;
            while j < items.len() {
                let Some(tj) = item_text(&items[j]) else {
                    break;
                };
                if tj.trim_start().starts_with(CHAPTER_HEADER) || !is_digest_card(&items[j]) {
                    break;
                }
                let Some(aj) = anchor_in_pack_text(&tj) else {
                    break;
                };
                match chap_of.get(aj.as_str()).copied() {
                    Some((cid2, _)) if cid2 == cid => {
                        last = j;
                        covers += 1;
                        j += 1;
                    }
                    _ => break,
                }
            }
            let text = render_chapter(ccard, cid, covers);
            let aligned_ids = item_ids.len() == items.len();
            let aligned_orig = item_orig.len() == items.len();
            items.splice(idx..=last, [InputItem::user_message(&text)]);
            if aligned_ids {
                item_ids.splice(idx..=last, [None]);
            }
            if aligned_orig {
                item_orig.splice(idx..=last, [String::new()]);
            }
            emitted.insert(cid.to_string());
            idx += 1;
        }
    }
    // 回合起点：非帧、非插话的 user 消息
    let starts: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(i, it)| {
            matches!(it, InputItem::Message { role, .. } if role == "user")
                && !crate::agent::history::is_round_frame(it)
                && !item_ids
                    .get(*i)
                    .and_then(|x| x.as_deref())
                    .map(|id| interjection_ids.contains(id))
                    .unwrap_or(false)
        })
        .map(|(i, _)| i)
        .collect();
    if starts.len() <= keep_turns {
        return 0;
    }
    let old_n = starts.len() - keep_turns;
    // 先全部规划（读 items 原文写包），再从后往前替换（避免下标位移）
    let mut plans: Vec<(usize, usize, String)> = Vec::new();
    let mut k = 0usize;
    while k < old_n {
        let start = starts[k];
        let Some(Some(anchor)) = item_ids.get(start).cloned() else {
            k += 1;
            continue;
        };
        // 被阶段卡覆盖：把同章的连续旧回合一起折成一张阶段卡（各回合原文包照写，供细节回读）
        if let Some((cid, ccard)) = chap_of.get(anchor.as_str()).copied() {
            if !emitted.contains(cid) {
                let mut j = k;
                while j + 1 < old_n {
                    let s2 = starts[j + 1];
                    let Some(Some(a2)) = item_ids.get(s2) else {
                        break;
                    };
                    if chap_of.get(a2.as_str()).map(|(c2, _)| *c2) != Some(cid) {
                        break;
                    }
                    j += 1;
                }
                // 写各回合原文包（与逐卡折叠同路径同内容）
                let mut all_ok = true;
                for kk in k..=j {
                    let s_kk = starts[kk];
                    let e_kk = if kk + 1 < starts.len() {
                        starts[kk + 1]
                    } else {
                        items.len()
                    };
                    let Some(Some(a_kk)) = item_ids.get(s_kk) else {
                        all_ok = false;
                        break;
                    };
                    let path = pack_path(session_id, a_kk);
                    if write_pack(&path, kk + 1, &items[s_kk..e_kk]).is_none() {
                        all_ok = false;
                    }
                }
                if all_ok {
                    let end = if j + 1 < starts.len() {
                        starts[j + 1]
                    } else {
                        items.len()
                    };
                    let text = render_chapter(ccard, cid, j - k + 1);
                    plans.push((start, end, text));
                    emitted.insert(cid.to_string());
                    k = j + 1;
                    continue;
                }
            }
            k += 1;
            continue;
        }
        let Some(card) = cards.get(&anchor) else {
            k += 1;
            continue;
        };
        let end = starts[k + 1];
        let path = pack_path(session_id, &anchor);
        let pack = write_pack(&path, k + 1, &items[start..end]);
        let text = render_card(card, pack.as_deref());
        plans.push((start, end, text));
        k += 1;
    }
    let n = plans.len();
    let ids_aligned = item_ids.len() == items.len();
    let orig_aligned = item_orig.len() == items.len();
    for (start, end, text) in plans.into_iter().rev() {
        items.splice(start..end, [InputItem::user_message(&text)]);
        if ids_aligned {
            item_ids.splice(start..end, [None]);
        }
        if orig_aligned {
            item_orig.splice(start..end, [String::new()]);
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: &str, content: &str, item_json: Option<&str>) -> crate::db::repos::MessageRow {
        crate::db::repos::MessageRow {
            id: format!("id-{}-{}", role, content.len()),
            session_id: "s".into(),
            role: role.into(),
            content: content.into(),
            item_json: item_json.map(str::to_string),
            created_at: String::new(),
        }
    }

    #[test]
    fn parse_card_tolerates_fences_and_prose() {
        let raw = "好的：\n```json\n{\"goal\":\"修滚动\",\"did\":[\"读 useChatScroll\"],\"result\":\"已修\",\"files\":[\"a.ts\"],\"open\":[],\"next\":\"验证\"}\n```\n完";
        let c = parse_card(raw).expect("should parse");
        assert_eq!(c.goal, "修滚动");
        assert_eq!(c.did, vec!["读 useChatScroll"]);
        assert_eq!(c.files, vec!["a.ts"]);
        assert!(parse_card("没有 JSON").is_none());
        assert!(parse_card("{\"goal\":\"\",\"did\":[],\"result\":\"\"}").is_none());
    }

    #[test]
    fn rollup_with_chapter_collapses_covered_turns_into_one_card() {
        let mut items = vec![
            InputItem::user_message("第1问"),
            InputItem::assistant_message("答1"),
            InputItem::user_message("第2问"),
            InputItem::assistant_message("答2"),
            InputItem::user_message("第3问"),
            InputItem::assistant_message("答3"),
        ];
        let mut ids: Vec<Option<String>> = vec![
            Some("a1".into()), None, Some("a2".into()), None, Some("a3".into()), None,
        ];
        let mut orig = vec![String::new(); 6];
        let mut cards = HashMap::new();
        for (a, g) in [("a1", "问题1"), ("a2", "问题2"), ("a3", "问题3")] {
            cards.insert(
                a.to_string(),
                DigestCard { goal: g.into(), result: format!("{g}结论"), ..Default::default() },
            );
        }
        let chap = DigestCard {
            goal: "阶段总目标".into(),
            did: vec!["阶段动作".into()],
            result: "阶段结论".into(),
            ..Default::default()
        };
        let chapters = vec![(
            "chap-xyz".to_string(),
            vec!["a1".to_string(), "a2".to_string()],
            chap,
        )];
        let sid = format!("test-chap-{}", std::process::id());
        let inter: HashSet<String> = HashSet::new();
        let n = rollup_history_with_chapters(
            &mut items, &mut ids, &mut orig, &inter, &cards, 1, &sid, &chapters,
        );
        assert_eq!(n, 1, "两旧回合折成一张阶段卡");
        assert_eq!(items.len(), 3, "阶段卡 + 最近 1 回合原文");
        assert_eq!(ids.len(), items.len(), "平行数组对齐");
        let t0 = match &items[0] {
            InputItem::Message { content, .. } => content.to_string(),
            _ => String::new(),
        };
        assert!(t0.contains("阶段摘要卡") && t0.contains("chap-xyz"), "{t0}");
        assert!(t0.contains("阶段总目标") && t0.contains("2 张回合摘要已合并"), "{t0}");
        let t1 = match &items[1] {
            InputItem::Message { content, .. } => content.to_string(),
            _ => String::new(),
        };
        assert!(t1.contains("第3问"), "最近回合原文保留: {t1}");
        let _ = std::fs::remove_dir_all(crate::mcp::spill::spill_dir(&sid));
    }

    #[test]
    fn merge_digest_cards_unions_fields() {
        let a = DigestCard { goal: "甲".into(), did: vec!["做A".into()], files: vec!["f1".into()], open: vec!["待1".into()], ..Default::default() };
        let b = DigestCard { goal: "乙".into(), did: vec!["做B".into(), "做A".into()], result: "成".into(), files: vec!["f1".into(), "f2".into()], ..Default::default() };
        let m = merge_digest_cards(vec![a, b]);
        assert!(m.did.contains(&"做A".into()) && m.did.contains(&"做B".into()));
        assert_eq!(m.files.len(), 2, "文件去重");
        assert_eq!(m.open, vec!["待1".to_string()]);
        assert_eq!(m.result, "成");
    }

    #[test]
    fn render_card_omits_empty_fields() {
        let c = DigestCard {
            goal: "查日志".into(),
            result: "找到 500 根因".into(),
            ..Default::default()
        };
        let t = render_card(&c, Some("D:/x/turn-1.json"));
        assert!(t.contains("诉求：查日志"));
        assert!(t.contains("结论：找到 500 根因"));
        assert!(!t.contains("做过："), "空字段不得渲染");
        assert!(t.contains("原文包：D:/x/turn-1.json"));
        let t2 = render_card(&c, None);
        assert!(!t2.contains("原文包："), "无原文包时不得带指针行");
    }

    #[test]
    fn material_reads_turn_and_caps() {
        let rows = vec![
            msg("user", "把滚动问题修好", None),
            msg("assistant", "先看 useChatScroll.ts", None),
            msg("tool", &"输出".repeat(500), None),
            msg("user", "插话：别忘了测", Some(r#"{"interjection":true}"#)),
        ];
        let m = build_material(&rows, 5000);
        assert!(m.starts_with("用户：把滚动问题修好"));
        assert!(m.contains("助手：先看 useChatScroll.ts"));
        assert!(m.contains("用户插话：插话：别忘了测"));
        let capped = build_material(&rows, 30);
        assert!(capped.chars().count() <= 30 + 10);
    }

    #[test]
    fn rollup_replaces_old_turns_and_keeps_recent_window() {
        let mk_user = |text: &str| InputItem::user_message(text);
        let mut items = vec![
            mk_user("第一轮"),
            InputItem::assistant_message("第一轮答"),
            mk_user("第二轮"),
            InputItem::assistant_message("第二轮答"),
            mk_user("第三轮"),
            InputItem::assistant_message("第三轮答"),
        ];
        let mut ids: Vec<Option<String>> = vec![
            Some("a1".into()),
            Some("m1".into()),
            Some("a2".into()),
            Some("m2".into()),
            Some("a3".into()),
            Some("m3".into()),
        ];
        let mut orig: Vec<String> = vec![String::new(); 6];
        let mut cards = HashMap::new();
        cards.insert(
            "a1".to_string(),
            DigestCard {
                goal: "第一轮目标".into(),
                result: "第一轮结论".into(),
                ..Default::default()
            },
        );
        cards.insert(
            "a2".to_string(),
            DigestCard {
                goal: "第二轮目标".into(),
                result: "第二轮结论".into(),
                ..Default::default()
            },
        );
        let n = rollup_history(
            &mut items,
            &mut ids,
            &mut orig,
            &HashSet::new(),
            &cards,
            1, // 只保留最近 1 回合原文
            "test-session-rollup",
        );
        assert_eq!(n, 2, "前两轮应有卡并被摘要化");
        assert_eq!(items.len(), 4, "两张摘要卡 + 最近一轮原文（user + assistant）");
        assert_eq!(ids.len(), items.len(), "平行数组必须等长");
        assert_eq!(orig.len(), items.len());
        let t = match &items[0] {
            InputItem::Message { content, .. } => content.to_string(),
            _ => String::new(),
        };
        assert!(t.contains("回合摘要卡"), "首条应为摘要卡: {t}");
        assert!(t.contains("第一轮目标"));
        // 最近一轮原文必须原样保留在末两位
        assert!(matches!(&items[2], InputItem::Message { content, .. } if content.to_string().contains("第三轮")));
        // 幂等：再跑一次没有可摘要的旧回合（窗口内只剩 1 回合的摘要 + 原文）
        let n2 = rollup_history(
            &mut items,
            &mut ids,
            &mut orig,
            &HashSet::new(),
            &cards,
            1,
            "test-session-rollup",
        );
        assert_eq!(n2, 0, "重复运行不应再动");
    }

    #[test]
    fn rollup_skips_turns_without_card_and_interjections_as_boundaries() {
        let mk_user = |text: &str| InputItem::user_message(text);
        let mut items = vec![
            mk_user("第1"),
            mk_user("插话"),
            InputItem::assistant_message("第1答"),
            mk_user("第2"),
            InputItem::assistant_message("第2答"),
            mk_user("第3"),
            InputItem::assistant_message("第3答"),
        ];
        let mut ids: Vec<Option<String>> = vec![
            Some("a1".into()),
            Some("ij".into()),
            Some("m1".into()),
            Some("a2".into()),
            Some("m2".into()),
            Some("a3".into()),
            Some("m3".into()),
        ];
        let mut orig: Vec<String> = vec![String::new(); 7];
        let mut cards = HashMap::new();
        cards.insert(
            "a1".to_string(),
            DigestCard {
                goal: "目标1".into(),
                ..Default::default()
            },
        );
        // a2 无卡 → 保持原文
        let mut inter = HashSet::new();
        inter.insert("ij".to_string());
        let n = rollup_history(&mut items, &mut ids, &mut orig, &inter, &cards, 1, "test-sess-2");
        assert_eq!(n, 1, "只有 a1 有卡可摘要；a2 无卡保持原文；插话不算回合起点");
        // 期望结构： [摘要卡(覆盖 a1..a2)] [a2原文, m2, a3, m3] => 5 条
        assert_eq!(items.len(), 5, "实际 {items:?}");
    }

    #[test]
    fn digest_card_is_detected() {
        let c = DigestCard {
            goal: "目标".into(),
            ..Default::default()
        };
        let it = InputItem::user_message(&render_card(&c, None));
        assert!(is_digest_card(&it), "摘要卡必须能被硬顶裁剪认出来并保留");
        assert!(!is_digest_card(&InputItem::user_message("普通用户消息")));
        assert!(!is_digest_card(&InputItem::assistant_message("【回合摘要卡 · 读侧蒸馏】")));
    }

    async fn test_pool() -> sqlx::SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    /// 端到端：build_history 在改写闸门放行时把窗口外回合替换为摘要卡，最近回合保留原文，
    /// 且两次重建逐字节稳定（幂等 → 不破前缀缓存）。
    #[tokio::test]
    async fn build_history_rolls_up_old_turns_into_digest_cards() {
        let pool = test_pool().await;
        let s = crate::db::repos::create_session(&pool, "t", "t").await.unwrap();
        let mut anchors = Vec::new();
        for i in 2..=4 {
            let a = crate::db::repos::insert_message(&pool, &s.id, "user", &format!("问题{i}"), None)
                .await
                .unwrap();
            crate::db::repos::insert_message(&pool, &s.id, "assistant", &format!("回答{i}"), None)
                .await
                .unwrap();
            anchors.push(a.id);
        }
        for (i, id) in anchors.iter().take(2).enumerate() {
            let card = DigestCard {
                goal: format!("目标{}", i + 2),
                result: format!("结论{}", i + 2),
                ..Default::default()
            };
            crate::db::repos::upsert_turn_digest(
                &pool,
                &s.id,
                id,
                "h",
                &serde_json::to_string(&card).unwrap(),
                "cheap",
            )
            .await
            .unwrap();
        }
        // 默认 keep_turns=2 → 3 轮里只摘第一轮？不：keep=2 → 只把第 1 轮摘成卡。
        // 这里两张卡里只有第一轮会被摘（第二张卡对应第 2 轮、仍在窗口内，保留原文）。
        let h = crate::agent::history::build_history(&pool, &s.id).await.unwrap();
        assert_eq!(h.items.len(), 5, "1 张摘要卡 + 两轮原文(4) = 5：{:?}", h.items);
        let t0 = match &h.items[0] {
            InputItem::Message { content, .. } => content.to_string(),
            _ => String::new(),
        };
        assert!(t0.contains("回合摘要卡") && t0.contains("目标2"), "首条应为第一轮摘要卡: {t0}");
        // 最近两轮原文保留（未被摘要化），第 2 轮仍在窗口内必须原样在窗口里
        let t2 = match &h.items[1] {
            InputItem::Message { content, .. } => content.to_string(),
            _ => String::new(),
        };
        assert!(t2.contains("问题3"), "第 2 轮原文应保留: {t2}");
        let t3 = match &h.items[3] {
            InputItem::Message { content, .. } => content.to_string(),
            _ => String::new(),
        };
        assert!(t3.contains("问题4"), "第 3 轮原文应保留: {t3}");
        // 幂等：再次装配逐字节一致（卡文本含固定原文包路径 → 不漂移）
        let h2 = crate::agent::history::build_history(&pool, &s.id).await.unwrap();
        assert_eq!(
            serde_json::to_string(&h.items).unwrap(),
            serde_json::to_string(&h2.items).unwrap(),
            "重复装配必须逐字节稳定"
        );
    }
}
