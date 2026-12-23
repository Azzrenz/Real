//! 工作流经验卡 —— 把每轮**真实执行过程**（工具调用序列 + 结论）提炼成「这类事怎么做」：
//! 做这件事的步骤、什么场景用、注意什么、怎么验证。
//!
//! 与另外两套的分工：
//! - `turn_digest`：这一轮**发生了什么**（诉求/结论/文件）——情节记忆，给旧回合压缩用。
//! - `evolution`  ：零散提醒候选（避坑/口径/偏好）——要点，人点采纳进规则池。
//! - 本模块        ：**流程经验**（步骤/注意事项/验证）——按「同类任务」检索，下轮开工前注入。
//!
//! 触发：回合结束、本轮工具调用 ≥ [`MIN_TOOLS`]（纯闲聊/直答不出卡）。
//! 模型：cheap_model → 失败用主模型兜底（与 turn_digest 同策略）。
//! 检索：`match_for` 按当轮原话确定性匹配（trigger 命中 / 字符 2-gram 覆盖），命中才注入（≤2 张）。
//! 种子：`D:\RealData\workflows\seed.jsonl`（WorkBuddy 侧沉淀，如「从零搭建 DAW 项目」的做法），
//!       以 `session_id=''` 全局卡入库，任何会话可命中。

use crate::model::types::{InputItem, ResponsesRequest};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

/// 本轮至少这么多次工具调用，才值得提炼工作流
pub const MIN_TOOLS: usize = 3;
/// 喂料总字符上限
const MATERIAL_CAP: usize = 8000;
/// WorkBuddy 侧种子文件（只读；不存在则跳过）
pub const SEED_FILE: &str = r"D:\RealData\workflows\seed.jsonl";
/// 单次注入的工作流卡上限
const MATCH_MAX: usize = 2;

/// registry 状态（0030）：校验通过才可注入；隔离/退休的卡留在库里可追溯、不参与 Replay。
pub const STATUS_QUALIFIED: &str = "qualified";
pub const STATUS_QUARANTINED: &str = "quarantined";
pub const STATUS_RETIRED: &str = "retired";

/// 开关（默认开；`REAL_TURN_WORKFLOW=0` 关）
pub fn enabled() -> bool {
    !matches!(
        std::env::var("REAL_TURN_WORKFLOW").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct WorkflowCard {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub when: Vec<String>,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub watch: Vec<String>,
    #[serde(default)]
    pub verify: Vec<String>,
    #[serde(default)]
    pub evidence: String,
}

const SYSTEM: &str = r#"你是「工作流经验提炼器」。只根据给你的一轮**真实执行过程**（用户诉求、实际工具调用序列、最终结论），提炼一张可复用的**做法卡**：下次遇到同类事情可以直接照着做。

只输出 JSON（不要代码块、不要多余文字）：
{"name":"这类任务的名字（≤18字，动宾短语，如「改 UI 控件后做像素对拍验收」）",
 "when":["什么场景/用户会怎么说时该用这张卡，2-4 条短词"],
 "steps":["做法步骤 3-6 条，每条≤45字，要泛化成同类任务的做法（可含关键工具/命令模式）"],
 "watch":["注意事项/坑 0-4 条，每条≤45字"],
 "verify":["怎么验证做成了 0-3 条，每条≤35字"],
 "evidence":"本轮依据（工具/文件，≤80字）"}

铁律：只写本轮真实做过/验证过的；不编造；步骤写「先…再…然后…」的顺序做法，不写流水账；最多 6 步；输出必须是一张卡。"#;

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

pub(crate) fn normalize(mut c: WorkflowCard) -> WorkflowCard {
    c.name = clip(&c.name, 30);
    c.evidence = clip(&c.evidence, 100);
    c.when = norm_list(c.when, 4, 24);
    c.steps = norm_list(c.steps, 6, 70);
    c.watch = norm_list(c.watch, 4, 60);
    c.verify = norm_list(c.verify, 3, 50);
    c
}

/// 解析模型输出（容忍代码块/前后废话，只取最外层 `{..}`）。
pub(crate) fn parse_card(raw: &str) -> Option<WorkflowCard> {
    let t = raw.trim();
    let a = t.find('{')?;
    let b = t.rfind('}')?;
    if b <= a {
        return None;
    }
    let c: WorkflowCard = serde_json::from_str(&t[a..=b]).ok()?;
    let c = normalize(c);
    if c.name.is_empty() || c.steps.is_empty() {
        return None;
    }
    Some(c)
}

fn is_interjection_row(m: &crate::db::repos::MessageRow) -> bool {
    m.item_json
        .as_deref()
        .and_then(|j| serde_json::from_str::<Value>(j).ok())
        .and_then(|v| v.get("interjection").and_then(|x| x.as_bool()))
        .unwrap_or(false)
}

/// 从本轮消息里抽「工具调用步骤」：`[run] command: ...` / `[run] 脚本(python)：...`
pub(crate) fn tool_steps(rows: &[crate::db::repos::MessageRow]) -> Vec<String> {
    let mut steps = Vec::new();
    for m in rows {
        if m.role != "assistant" {
            continue;
        }
        let Some(ij) = m.item_json.as_deref() else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(ij) else {
            continue;
        };
        let Some(tcs) = v.get("tool_calls").and_then(|x| x.as_array()) else {
            continue;
        };
        for tc in tcs {
            let name = tc.get("name").and_then(|x| x.as_str()).unwrap_or("tool");
            let args = tc.get("arguments").and_then(|x| x.as_str()).unwrap_or("");
            let arg_v: Option<Value> = serde_json::from_str(args).ok();
            let brief = match &arg_v {
                Some(a) if a.get("command").and_then(|x| x.as_str()).is_some() => {
                    format!("command: {}", clip(a["command"].as_str().unwrap_or(""), 170))
                }
                Some(a) if a.get("script").is_some() => {
                    let sc = &a["script"];
                    let lang = sc.get("lang").and_then(|x| x.as_str()).unwrap_or("script");
                    let code = sc.get("code").and_then(|x| x.as_str()).unwrap_or("");
                    let first = code.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                    format!("脚本({lang})：{}", clip(first, 130))
                }
                Some(a) => clip(&a.to_string(), 150),
                None => clip(args, 150),
            };
            steps.push(format!("[{name}] {brief}"));
        }
    }
    steps
}

fn build_material(rows: &[crate::db::repos::MessageRow], steps: &[String]) -> String {
    let ask = rows
        .first()
        .map(|m| clip(&m.content, 360))
        .unwrap_or_default();
    let verdict = rows
        .iter()
        .rev()
        .find(|m| m.role == "assistant" && !m.content.trim().is_empty())
        .map(|m| clip(&m.content, 600))
        .unwrap_or_default();
    let mut out = format!("用户诉求：{ask}\n\n执行过程（{} 次工具调用）：\n", steps.len());
    for (i, s) in steps.iter().enumerate() {
        let line = format!("{}. {s}\n", i + 1);
        if out.chars().count() + line.chars().count() > MATERIAL_CAP {
            out.push_str("…（后续步骤略）\n");
            break;
        }
        out.push_str(&line);
    }
    out.push_str("\n最终结论：");
    out.push_str(&verdict);
    out
}

pub(crate) fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

/// 廉价模型熔断截止（Unix 秒）：失败后 10 分钟内直接走主模型，不再每次白等 429
static CHEAP_DOWN_UNTIL: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

async fn distill(state: &AppState, session_id: &str, material: &str) -> (Option<WorkflowCard>, String) {
    let main = state.effective_model(session_id).await;
    let cheap = {
        let s = state.settings.read().await;
        crate::config::settings::cheap_model(&s, &main)
    };
    let req = |model: &str| {
        ResponsesRequest::builder(model)
            .instructions(SYSTEM.to_string())
            .input(vec![InputItem::user_message(material)])
            .temperature(0.2)
            .reasoning_effort("none")
            .max_output_tokens(1400)
            .user(session_id)
            .build()
    };
    let cheap_skipped =
        cheap != main && now_secs() < CHEAP_DOWN_UNTIL.load(std::sync::atomic::Ordering::Relaxed);
    if !cheap_skipped {
        match state.llm.stream_complete(&req(&cheap)).await {
            Ok(r) => {
                if let Some(c) = parse_card(&r.output_text) {
                    return (Some(c), cheap);
                }
            }
            Err(_) => {
                if cheap != main {
                    CHEAP_DOWN_UNTIL.store(now_secs() + 600, std::sync::atomic::Ordering::Relaxed);
                }
                tracing::warn!(session = %session_id, model = %cheap, "工作流提炼：廉价模型失败，转主模型兜底");
            }
        }
    }
    if main != cheap {
        if let Ok(r) = state.llm.stream_complete(&req(&main)).await {
            if let Some(c) = parse_card(&r.output_text) {
                return (Some(c), main);
            }
        }
    }
    (None, String::new())
}

/// 回合结束调用（后台 spawn）：本轮有足够工具调用 → 提炼工作流卡落库。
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
    let turn = &rows[pos..];
    let steps = tool_steps(turn);
    if steps.len() < MIN_TOOLS {
        return;
    }
    let material = build_material(turn, &steps);
    let hash = fnv1a_hex(material.as_bytes());
    // 幂等/复用：同起点同原文已出过卡 → 跳过（不重复烧钱）
    if let Ok(Some(old)) = crate::db::repos::get_workflow(&state.pool, session_id, &anchor).await {
        if old.source_hash == hash {
            return;
        }
    }
    let (card, model) = distill(state, session_id, &material).await;
    let Some(card) = card else {
        tracing::warn!(session = %session_id, "工作流提炼：两种模型均未产出可解析卡（本轮不出卡）");
        return;
    };
    // Qualify（落地校验）：卡里步骤要能在本轮真实执行过程里找到依据，没过 → quarantined（不注入）
    let (status, note) = qualify_card(&card, &material);
    let Ok(card_json) = serde_json::to_string(&card) else {
        return;
    };
    match crate::db::repos::upsert_workflow(
        &state.pool,
        session_id,
        &anchor,
        &card.name,
        &card_json,
        "auto",
        &model,
        &hash,
        status,
        &note,
    )
    .await
    {
        Ok(()) => tracing::info!(
            session = %session_id, model = %model, steps = steps.len(),
            name = %card.name, status, note = %note, "工作流经验卡已落库"
        ),
        Err(e) => tracing::warn!(session = %session_id, error = %e, "工作流经验卡落库失败"),
    }
}

/// 字符 2-gram 集合（skip 空白/标点）—— 确定性匹配用
pub(crate) fn bigrams(text: &str) -> HashSet<String> {
    let lower: Vec<char> = text.to_lowercase().chars().collect();
    let mut out = HashSet::new();
    let mut prev: Option<char> = None;
    for &c in &lower {
        if c.is_whitespace() || c.is_ascii_punctuation() {
            prev = None;
            continue;
        }
        if let Some(p) = prev {
            let mut g = String::with_capacity(8);
            g.push(p);
            g.push(c);
            out.insert(g);
        }
        prev = Some(c);
    }
    out
}

pub(crate) fn card_of(row: &crate::db::repos::WorkflowRow) -> Option<WorkflowCard> {
    serde_json::from_str::<WorkflowCard>(&row.card_json).ok()
}

/// 工作流卡落地校验：确定性、零模型调用 —— 步骤必须能在本轮真实执行过程里找到依据。
/// 经验（校验 / 可追溯）：不合格卡标 quarantined 隔离而不删除，保留可追溯；硬过滤（status）先于打分，不被权重绕过。
/// - 结构：name 非空且 steps ≥ 2（normalize 后）；
/// - 证据落地：每个 step 至少 40% 的字符 2-gram 命中本轮执行过程，或含一个 ≥3 字符的 ASCII 词出现在过程里；
/// - 整卡 ≥ 50% 的步骤有落地依据 → qualified，否则 quarantined（隔离、不参与注入/Replay）。
pub fn qualify_card(card: &WorkflowCard, material: &str) -> (&'static str, String) {
    if card.name.trim().is_empty() || card.steps.len() < 2 {
        return (STATUS_QUARANTINED, "结构不合格：缺 name 或步骤<2".into());
    }
    let mat = bigrams(material);
    if mat.is_empty() {
        return (STATUS_QUARANTINED, "无可比对的执行过程".into());
    }
    let mat_low = material.to_lowercase();
    let mut grounded = 0usize;
    for st in &card.steps {
        let g = bigrams(st);
        let ascii_ok = st
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'))
            .filter(|w| w.chars().count() >= 3)
            .any(|w| mat_low.contains(&w.to_lowercase()));
        let overlap = g.iter().filter(|x| mat.contains(*x)).count();
        let ratio = if g.is_empty() { 0.0 } else { overlap as f32 / g.len() as f32 };
        if ascii_ok || ratio >= 0.40 {
            grounded += 1;
        }
    }
    let frac = grounded as f32 / card.steps.len() as f32;
    if frac >= 0.50 {
        (
            STATUS_QUALIFIED,
            format!("Qualify 通过：{grounded}/{} 步有本轮证据", card.steps.len()),
        )
    } else {
        (
            STATUS_QUARANTINED,
            format!("Qualify 未过：仅 {grounded}/{} 步能对上本轮执行过程", card.steps.len()),
        )
    }
}

/// 按当轮原话匹配可复用的工作流卡（确定性）：trigger 命中 ×3 + 2-gram 覆盖 ×2。
/// 命中即记一次 hits。失败静默（返回空，不影响主流程）。
pub async fn match_for(
    pool: &sqlx::SqlitePool,
    session_id: &str,
    input: &str,
    max: usize,
) -> Vec<(crate::db::repos::WorkflowRow, WorkflowCard)> {
    let Ok(rows) = crate::db::repos::list_workflows(pool).await else {
        return Vec::new();
    };
    if rows.is_empty() {
        return Vec::new();
    }
    let ql = input.to_lowercase();
    let qg = bigrams(input);
    if qg.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(f32, usize)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        // Replay 只吃通过 Qualify 的卡（quarantined / retired 隔离）
        if r.status != STATUS_QUALIFIED {
            continue;
        }
        let Some(c) = card_of(r) else {
            continue;
        };
        let mut trig = 0u32;
        let mut corpus = String::new();
        corpus.push_str(&c.name);
        corpus.push(' ');
        for w in &c.when {
            corpus.push_str(w);
            corpus.push(' ');
            if !w.is_empty()
                && if w.is_ascii() {
                    ql.contains(&w.to_lowercase())
                } else {
                    input.contains(w.as_str())
                }
            {
                trig += 1;
            }
        }
        for s in c.steps.iter().take(3) {
            corpus.push_str(s);
            corpus.push(' ');
        }
        let cg = bigrams(&corpus);
        let ov = qg.iter().filter(|g| cg.contains(*g)).count();
        let ratio = ov as f32 / qg.len() as f32;
        if trig == 0 && !(ov >= 4 && ratio >= 0.30) {
            continue;
        }
        let same_sess = if r.session_id == session_id && !r.session_id.is_empty() {
            0.5
        } else {
            0.0
        };
        // 离线整理晋升的全局卡是规范版：同名去重时优先它
        let promoted_bonus = if r.session_id.is_empty() && r.source == "consolidated" {
            0.2
        } else {
            0.0
        };
        // 结果归因权重：命中后成功加权、失败降权（好卡多出现，坏卡沉底）
        let w = (1.0 + 0.15 * (r.used_ok.max(0) as f32).min(4.0)
            - 0.25 * (r.used_fail.max(0) as f32).min(4.0))
            .clamp(0.3, 1.5);
        scored.push((
            (trig as f32 * 3.0 + ratio * 2.0 + same_sess + promoted_bonus) * w,
            i,
        ));
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<(crate::db::repos::WorkflowRow, WorkflowCard)> = Vec::new();
    let mut seen_name: HashSet<String> = HashSet::new();
    for (_, i) in scored {
        let r = rows[i].clone();
        if !seen_name.insert(r.name.to_lowercase()) {
            continue; // 同名去重（全局种子 + 本地自动卡撞名时只留高分那张）
        }
        if let Some(c) = card_of(&r) {
            let _ = crate::db::repos::bump_workflow_hits(pool, &r.session_id, &r.anchor_id).await;
            out.push((r, c));
            if out.len() >= max.min(MATCH_MAX).max(1) {
                break;
            }
        }
    }
    out
}

/// 注入文本（每轮命中才进 memory_ctx）。
pub fn render_block(hits: &[(crate::db::repos::WorkflowRow, WorkflowCard)]) -> String {
    if hits.is_empty() {
        return String::new();
    }
    let mut out = String::from("【可复用工作流 · 同类任务以往做法（仅供参考，不替代本轮判断）】");
    for (_, c) in hits {
        out.push_str(&format!("\n▸ {}", c.name));
        if !c.steps.is_empty() {
            let steps: Vec<String> = c
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| format!("{}) {}", i + 1, s))
                .collect();
            out.push_str(&format!("\n  步骤：{}", steps.join(" ")));
        }
        if !c.watch.is_empty() {
            out.push_str(&format!("\n  注意：{}", c.watch.join("；")));
        }
        if !c.verify.is_empty() {
            out.push_str(&format!("\n  验证：{}", c.verify.join("；")));
        }
    }
    out
}

/// WorkBuddy 侧种子导入（幂等）：`D:\RealData\workflows\seed.jsonl` 每行 `{id,name,when,steps,watch,verify,evidence}`。
/// 以 `session_id=''` 全局卡入库（source=workbuddy）；文件不存在直接跳过。返回导入条数。
pub async fn seed_builtin(pool: &sqlx::SqlitePool) -> usize {
    let Ok(raw) = std::fs::read_to_string(SEED_FILE) else {
        return 0;
    };
    let mut n = 0usize;
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        #[derive(Deserialize)]
        struct Seed {
            #[serde(default)]
            id: String,
            #[serde(flatten)]
            card: WorkflowCard,
        }
        let Ok(s) = serde_json::from_str::<Seed>(line) else {
            continue;
        };
        let card = normalize(s.card);
        if s.id.trim().is_empty() || card.name.is_empty() || card.steps.is_empty() {
            continue;
        }
        let Ok(card_json) = serde_json::to_string(&card) else {
            continue;
        };
        let hash = fnv1a_hex(card_json.as_bytes());
        if crate::db::repos::upsert_workflow(
            pool,
            "",
            s.id.trim(),
            &card.name,
            &card_json,
            "workbuddy",
            "",
            &hash,
            STATUS_QUALIFIED,
            "seed",
        )
        .await
        .is_ok()
        {
            n += 1;
        }
    }
    if n > 0 {
        tracing::info!(n, file = SEED_FILE, "工作流种子已导入（全局卡）");
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repos::MessageRow;

    fn row(role: &str, content: &str, ij: Option<&str>) -> MessageRow {
        MessageRow {
            id: format!("id-{role}-{}", content.len()),
            session_id: "s".into(),
            role: role.into(),
            content: content.into(),
            item_json: ij.map(str::to_string),
            created_at: String::new(),
        }
    }

    #[test]
    fn parse_card_tolerates_prose_and_normalizes() {
        let raw = "ok:\n```json\n{\"name\":\"改 UI 后对拍验收\",\"when\":[\"改界面\",\"ui\"],\"steps\":[\"先编译\",\"再跑 gate\",\"截图对拍\"],\"watch\":[\"0 像素差\"],\"verify\":[\"diff=0\"],\"evidence\":\"cargo test + ui shot\"}\n```";
        let c = parse_card(raw).expect("应解析");
        assert_eq!(c.name, "改 UI 后对拍验收");
        assert_eq!(c.steps.len(), 3);
        assert!(parse_card("没有 JSON").is_none());
        assert!(parse_card("{\"name\":\"缺步骤\",\"steps\":[]}").is_none());
    }

    #[test]
    fn tool_steps_reads_run_commands() {
        let ij1 = r#"{"type":"message","role":"assistant","content":[],"tool_calls":[{"name":"run","arguments":"{\"command\": \"cd /d/Clef && cargo check\"}"}]}"#;
        let ij2 = r#"{"type":"message","role":"assistant","content":[],"tool_calls":[{"name":"run","arguments":"{\"script\": {\"lang\": \"python\", \"code\": \"print(1)\\nprint(2)\"}}"}]}"#;
        let rows = vec![row("user", "修滚动条", None), row("assistant", "", Some(ij1)), row("assistant", "", Some(ij2))];
        let s = tool_steps(&rows);
        assert_eq!(s.len(), 2);
        assert!(s[0].contains("[run]") && s[0].contains("cargo check"));
        assert!(s[1].contains("脚本(python)") && s[1].contains("print(1)"));
    }

    #[test]
    fn render_block_lists_steps_watch_verify() {
        let c = WorkflowCard {
            name: "改 UI 后对拍".into(),
            steps: vec!["先编译".into(), "截图对拍".into()],
            watch: vec!["0 像素差".into()],
            verify: vec!["diff=0".into()],
            ..Default::default()
        };
        let r = crate::db::repos::WorkflowRow {
            session_id: String::new(),
            anchor_id: "wb:x".into(),
            name: c.name.clone(),
            card_json: serde_json::to_string(&c).unwrap(),
            source: "workbuddy".into(),
            model: String::new(),
            source_hash: String::new(),
            hits: 0,
            created_at: String::new(),
            status: STATUS_QUALIFIED.into(),
            qualify_note: String::new(),
            qualified_at: None,
            last_used_at: None,
            used_ok: 0,
            used_fail: 0,
        };
        let txt = render_block(&[(r, c)]);
        assert!(txt.contains("【可复用工作流"));
        assert!(txt.contains("1) 先编译 2) 截图对拍"));
        assert!(txt.contains("注意：0 像素差"));
        assert!(txt.contains("验证：diff=0"));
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

    #[tokio::test]
    async fn match_for_hits_seeded_workflow_by_trigger() {
        let pool = test_pool().await;
        let card = WorkflowCard {
            name: "UI 改动后对拍验收".into(),
            when: vec!["改界面".into(), "UI".into()],
            steps: vec!["先编译".into(), "跑门禁".into(), "截图对拍".into()],
            ..Default::default()
        };
        crate::db::repos::upsert_workflow(
            &pool,
            "",
            "wb:ui",
            &card.name,
            &serde_json::to_string(&card).unwrap(),
            "workbuddy",
            "",
            "h",
            STATUS_QUALIFIED,
            "seed",
        )
        .await
        .unwrap();
        let hits = match_for(&pool, "sess-1", "帮我把这个界面的按钮改一下，改界面后怎么验收", 2).await;
        assert_eq!(hits.len(), 1, "应命中 UI 改动工作流");
        assert_eq!(hits[0].0.hits, 0, "返回快照里的 hits 是自增前");
        let misses = match_for(&pool, "sess-1", "今天天气怎么样", 2).await;
        assert!(misses.is_empty(), "无关问句不应命中");
    }

    #[test]
    fn qualify_requires_evidence_and_structure() {
        let material = "用户诉求：改滚动\n执行过程：\n1. [run] command: cd /d/real && grep -n scrollTop client/src/hooks.ts\n2. [run] command: npm run build\n3. [run] command: npm run typecheck\n最终结论：已修复 build 通过";
        let good = WorkflowCard {
            name: "修滚动条后跑构建".into(),
            steps: vec![
                "grep scrollTop 定位滚动逻辑".into(),
                "npm run build 验证构建".into(),
                "npm run typecheck 过类型检查".into(),
            ],
            ..Default::default()
        };
        let (st, note) = qualify_card(&good, material);
        assert_eq!(st, STATUS_QUALIFIED, "{note}");
        let hallucinated = WorkflowCard {
            name: "部署生产集群".into(),
            steps: vec![
                "调用 terraform 申请节点".into(),
                "配置负载均衡并灰度发布".into(),
                "观测 30 分钟错误率回滚预案".into(),
            ],
            ..Default::default()
        };
        let (st2, _) = qualify_card(&hallucinated, material);
        assert_eq!(st2, STATUS_QUARANTINED);
        let one_step = WorkflowCard { name: "x".into(), steps: vec!["只一步".into()], ..Default::default() };
        assert_eq!(qualify_card(&one_step, material).0, STATUS_QUARANTINED);
    }

    #[tokio::test]
    async fn quarantined_card_never_replayed() {
        let pool = test_pool().await;
        let card = WorkflowCard {
            name: "UI 改动后对拍验收".into(),
            when: vec!["改界面".into(), "UI".into()],
            steps: vec!["先编译".into(), "跑门禁".into(), "截图对拍".into()],
            ..Default::default()
        };
        crate::db::repos::upsert_workflow(
            &pool, "", "bad:ui", &card.name, &serde_json::to_string(&card).unwrap(),
            "auto", "", "h", STATUS_QUARANTINED, "未过",
        )
        .await
        .unwrap();
        let hits = match_for(&pool, "sess-1", "改界面后怎么验收", 2).await;
        assert!(hits.is_empty(), "quarantined 卡不应被注入");
    }
}
