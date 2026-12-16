//! 自动沉淀：任务完成后跑一次复盘，产出「候选经验」——**落盘待审**，人点头才进技能库/记忆（P4）。

use crate::error::AppResult;
use crate::model::types::{InputItem, ResponsesRequest};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqlitePool;

/// 门控：本轮至少 3 次工具调用才值得复盘（宁滥勿缺：宁可多提炼一条废候选让人点忽略，
/// 也不要漏掉一次真经验。低于 3 次多是闲聊/直答，没什么过程可复盘）。
const MIN_TOOLS: usize = 3;
/// 回答太短（<80 字）说明没什么结论可提炼，复盘只会产垃圾桶候选。
const MIN_ANSWER_CHARS: usize = 80;
/// 「有结论」的判据：回答 ≥120 字。与"动过文件"并列——纯诊断轮（读代码、定位根因、
/// 给判断，一字未写）的答案往往上千字，那才是 DAW 项目最值钱的经验，不能被漏掉。
const CONCLUSION_CHARS: usize = 120;
/// 只有这三个工具会写文件。一轮里一次都没写过文件（只读、只查、只跑查看类命令）
const MUTATING_TOOLS: [&str; 3] = ["write", "edit", "modify"];
/// 喂给复盘的工具记录上限（多了费 token，少了看不出模式）
const TOOL_FEED: i64 = 8;
/// 取多少条 tool 事件来还原"最近工具调用"：每次调用有 running/done 两拍，
/// 8 条事件只覆盖 4 次调用 —— 查最后 4 步全是 run/read 时会把"本轮明明改过文件"
/// 误判成纯只读。放宽到 24 条事件（≈12 次调用）再筛 done 拍。
const TOOL_FEED_EVENTS: i64 = 24;
/// 结论喂料上限：长答案截断，复盘看的是"做了什么"不是复述全文
const ANSWER_FEED: usize = 600;

const SYSTEM: &str = r#"你是经验提炼器。从这一轮任务里挑出**可复用**的经验——下次遇同类任务真会用到的那种。

只挑五类：
1. 避坑：踩过的错、失败路径、工具限制
2. 流程：多步可复用操作
3. 外部源：核实过的入口/链接
4. 用户偏好：用户明确的纠正或认可
5. 口径：用户**反复纠正过**的判断标准（什么算做完、什么不做、先给结论还是先铺背景）

判定：
- 动作型（流程/脚本/带参数调用）→ type="skill"
- 信息型（事实/偏好/约定/数据）→ type="memory"
- 判断型（"以后都这样"、"别给我形容词"、"先给结论"这类**规矩**）→ type="rule"

铁律：
- 每条必须带 evidence（来自本轮哪个工具、哪句用户原话）。**没有证据的不写**——宁缺毋滥。
- type="rule" 的 name 写成短句（≤16 字），body 写这条规矩的完整表述。
- 已有技能清单里若有同类，填 merge_into（已有技能名），body 只写"要补的那一段"，不要重写全篇。
- 一轮最多 3 条。没什么可复用的就输出 {"items":[]}，不要凑数。

输出 JSON（不要代码块、不要解释）：
{"items":[{"type":"skill","name":"…","category":"架构|UI|工程|排障|应用","summary":"一句话","evidence":"…","body":"…","merge_into":"可选"}]}"#;

/// 任务完成后调用：够格就跑一次复盘，把候选经验推给前端。**任何失败都静默**——
pub async fn maybe_suggest(
    state: &AppState,
    session_id: &str,
    user_input: &str,
    answer: &str,
    tool_calls: usize,
    model: &str,
) {
    // 总开关：REAL_EVOLUTION=0 可整体关掉（默认开——只落候选，进不进库由人点）
    if std::env::var("REAL_EVOLUTION").map(|v| v == "0").unwrap_or(false) {
        return;
    }
    // 基础门槛先看（工具次数 + 回答长度），不过就省掉一次 DB 查询。
    if tool_calls < MIN_TOOLS || answer.trim().chars().count() < MIN_ANSWER_CHARS {
        return;
    }
    let tools = recent_tools(state, session_id).await;
    if tools.is_empty() {
        return;
    }
    // 宁滥勿缺：动过文件 **或** 回答够长（纯诊断轮的结论）都够格。
    if !worth_reviewing(tool_calls, answer, &tools) {
        return;
    }
    let mut known = known_skill_names();
    // 已采纳过的经验也要喂回去：否则复盘换个说法再建议一遍，人得重复点"忽略"。
    // 查不到就当没有（复盘是旁路，不能因为一张表读失败把主任务拖住），但要留痕。
    match adopted_names(&state.pool).await {
        Ok(names) => known.extend(names),
        Err(e) => tracing::warn!(error = %e, "读取已采纳经验失败：本轮判重少一道"),
    }
    // 门控看全部（≈12 次调用）里有没有动过文件；喂给模型的只留最近 TOOL_FEED 条，省 token。
    let feed: Vec<String> = tools[tools.len().saturating_sub(TOOL_FEED as usize)..].to_vec();
    let brief = build_brief(user_input, answer, &feed, &known);

    let req = ResponsesRequest::builder(model)
        .instructions(SYSTEM.to_string())
        .input(vec![InputItem::user_message(&brief)])
        .temperature(0.2)
        // 复盘只是"从给定材料里挑 JSON"：不需要长思考。GLM 思考恒开会把
        // max_output_tokens 全吃在 reasoning_content 里、content 为空（实测 1200 全被吃掉
        // → finish_reason=length、output_text=""，复盘永远静默失败）。传 none：
        // GLM 映射成 reasoning_effort=low（实测秒回且不再吐出占额度的推理）；
        // DeepSeek 直接关思考。预算同时放宽，给最多 3 条经验留余量。
        .reasoning_effort("none")
        .max_output_tokens(2400)
        .user(session_id)
        .build();

    let res = match state.llm.stream_complete(&req).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(session = %session_id, error = %e, "复盘调用失败（本轮不出候选）");
            return;
        }
    };
    let items = parse_candidates(&res.output_text);
    if items.is_empty() {
        // 空输出（额度被思考吃光等）与"模型判定没有可复用经验"不是一回事，留痕便于排查。
        if res.output_text.trim().is_empty() {
            tracing::warn!(
                session = %session_id, model = %model,
                reasoning_chars = res.reasoning.len(),
                "复盘返回空文本（没有可解析的 items）"
            );
        }
        return;
    }
    // 落盘（去重）后再推前端：刷新、重启都还在，「采纳/忽略」才有对象可点。
    let agent_id = crate::db::repos::get_session_agent_id(&state.pool, session_id)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let items = persist_candidates(&state.pool, session_id, &agent_id, items).await;
    if items.is_empty() {
        return;
    }
    let _ = crate::sse::emit(
        state,
        session_id,
        crate::sse::EV_EVOLUTION,
        json!({ "items": items, "tool_calls": tool_calls }),
    )
    .await;
}

// ── 候选账（P4）：落盘、去重、查询 ──

/// 一个会话最多攒多少条待定候选。复盘每轮最多 3 条，攒到 50 条说明用户很久没看——
/// 再往里塞只会把界面淹没；旧的仍留在库里，只是不再新增。
pub const MAX_PENDING_PER_SESSION: i64 = 50;
/// 已决（采纳/忽略）的行保留多少条。这些是"为什么没长出来"的凭据，不无限留。
const DECIDED_KEEP: i64 = 500;

/// 一条候选（DB 行）。`status`：pending | adopted | rejected。
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Candidate {
    pub id: i64,
    pub session_id: String,
    pub agent_id: String,
    pub kind: String,
    pub name: String,
    pub category: String,
    pub summary: String,
    pub evidence: String,
    pub body: String,
    pub merge_into: String,
    pub status: String,
    pub created_at: String,
    pub decided_at: String,
    pub adopted_ref: String,
}

/// 候选入库：**同 kind+name 已有待定/已采纳的就不再插**（防二次复盘重复建议）。
/// 返回带 `id` 的候选（只含本次新插入的），供 SSE 直接推给前端。
///
/// 兜底两条：单会话待定上限（`MAX_PENDING_PER_SESSION`）、已决总量回收（`DECIDED_KEEP`）。
/// 写库失败**不静默**：日志留痕，函数照常返回（复盘不该把主任务拖挂）。
pub async fn persist_candidates(
    pool: &SqlitePool,
    session_id: &str,
    agent_id: &str,
    items: Vec<Value>,
) -> Vec<Value> {
    let mut out = Vec::new();
    let mut pending_n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM evolution_candidates WHERE session_id = ?1 AND status = 'pending'",
    )
    .bind(session_id)
    .fetch_one(pool)
    .await
    .unwrap_or(0);
    for it in items {
        if pending_n >= MAX_PENDING_PER_SESSION {
            tracing::warn!(
                session = %session_id, pending = pending_n, cap = MAX_PENDING_PER_SESSION,
                "待定候选已到上限：本轮新经验不再入账（旧的仍可采纳/忽略）"
            );
            break;
        }
        let kind = it.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if !matches!(kind, "skill" | "memory" | "rule") {
            continue;
        }
        let name = crate::routes::skills::sanitize_skill_name(
            it.get("name").and_then(|v| v.as_str()).unwrap_or(""),
        );
        if name.is_empty() {
            continue;
        }
        let text = |k: &str| {
            it.get(k)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("")
                .to_string()
        };
        let (summary, evidence) = (text("summary"), text("evidence"));
        if summary.is_empty() || evidence.is_empty() {
            continue;
        }
        let res = sqlx::query(
            "INSERT OR IGNORE INTO evolution_candidates \
             (session_id, agent_id, kind, name, category, summary, evidence, body, merge_into, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )
        .bind(session_id)
        .bind(agent_id)
        .bind(kind)
        .bind(&name)
        .bind(text("category"))
        .bind(&summary)
        .bind(&evidence)
        .bind(text("body"))
        .bind(text("merge_into"))
        .bind(crate::db::repos::now())
        .execute(pool)
        .await;
        match res {
            Ok(r) if r.rows_affected() == 0 => continue,
            Ok(r) => {
                pending_n += 1;
                out.push(json!({
                    "id": r.last_insert_rowid(),
                    "type": kind,
                    "name": name,
                    "category": text("category"),
                    "summary": summary,
                    "evidence": evidence,
                    "body": text("body"),
                    "merge_into": text("merge_into"),
                    "status": "pending",
                }));
            }
            Err(e) => {
                // 静默丢候选 = 用户永远不知道自己少学了一条。至少留痕。
                tracing::warn!(session = %session_id, name = %name, error = %e, "候选入库失败");
            }
        }
    }
    prune_decided(pool).await;
    out
}

/// 回收已决行：只留最近 `DECIDED_KEEP` 条。失败只记日志（回收不是主路径）。
async fn prune_decided(pool: &SqlitePool) {
    if let Err(e) = sqlx::query(
        "DELETE FROM evolution_candidates WHERE status != 'pending' AND id NOT IN (\
            SELECT id FROM evolution_candidates WHERE status != 'pending' \
            ORDER BY COALESCE(decided_at, created_at) DESC, id DESC LIMIT ?1)",
    )
    .bind(DECIDED_KEEP)
    .execute(pool)
    .await
    {
        tracing::warn!(error = %e, "已决候选回收失败（不影响本次写入）");
    }
}

/// 某会话的候选：待定在前，其余按时间倒序。
pub async fn list_by_session(
    pool: &SqlitePool,
    session_id: &str,
    limit: i64,
) -> AppResult<Vec<Candidate>> {
    Ok(sqlx::query_as::<_, Candidate>(
        "SELECT * FROM evolution_candidates WHERE session_id = ?1 \
         ORDER BY CASE status WHEN 'pending' THEN 0 ELSE 1 END, created_at DESC, id DESC LIMIT ?2",
    )
    .bind(session_id)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

/// 全库待定候选（工作台卡片用）：新的在前。
pub async fn pending(pool: &SqlitePool, limit: i64) -> AppResult<Vec<Candidate>> {
    Ok(sqlx::query_as::<_, Candidate>(
        "SELECT * FROM evolution_candidates WHERE status = 'pending' ORDER BY created_at DESC, id DESC LIMIT ?1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

/// 已采纳的最近几条（工作台给"长出了什么"一个交代）。
pub async fn recently_adopted(pool: &SqlitePool, limit: i64) -> AppResult<Vec<Candidate>> {
    Ok(sqlx::query_as::<_, Candidate>(
        "SELECT * FROM evolution_candidates WHERE status = 'adopted' \
         ORDER BY decided_at DESC, id DESC LIMIT ?1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &SqlitePool, id: i64) -> AppResult<Option<Candidate>> {
    Ok(sqlx::query_as::<_, Candidate>("SELECT * FROM evolution_candidates WHERE id = ?1")
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

/// 决定落库：只允许改一次（已决的再点不重复落盘/重复写技能）。
///
/// 三种结果必须分开：`Ok(true)` 决定成功、`Ok(false)` 已经是终态、`Err` 数据库出错。
/// 早前把 Err 也折成 false，用户会看到"这条已处理过"——一句和事实无关的话。
pub async fn decide(
    pool: &SqlitePool,
    id: i64,
    status: &str,
    adopted_ref: &str,
) -> AppResult<bool> {
    let r = sqlx::query(
        "UPDATE evolution_candidates SET status = ?2, decided_at = ?3, adopted_ref = ?4 \
         WHERE id = ?1 AND status = 'pending'",
    )
    .bind(id)
    .bind(status)
    .bind(crate::db::repos::now())
    .bind(adopted_ref)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// 已采纳的经验名（喂回复盘做判重）。
pub async fn adopted_names(pool: &SqlitePool) -> AppResult<Vec<String>> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT name FROM evolution_candidates WHERE status = 'adopted' ORDER BY decided_at DESC LIMIT 200",
    )
    .fetch_all(pool)
    .await?)
}

/// 本轮值不值得复盘（纯函数，便于单测）。
/// 三道：① 工具次数 ≥ MIN_TOOLS；② 回答 ≥ MIN_ANSWER_CHARS（有东西可提炼）；
/// ③ 动过文件 **或** 回答 ≥ CONCLUSION_CHARS（纯诊断轮的结论也算经验）。
/// `tool_lines` 传空时按"没动过文件"处理（只用于早退的第一道检查）。
fn worth_reviewing(tool_calls: usize, answer: &str, tool_lines: &[String]) -> bool {
    if tool_calls < MIN_TOOLS || answer.trim().chars().count() < MIN_ANSWER_CHARS {
        return false;
    }
    let mutated = tool_lines
        .iter()
        .any(|line| MUTATING_TOOLS.contains(&tool_name_of_line(line)));
    mutated || answer.trim().chars().count() >= CONCLUSION_CHARS
}

/// 展示行「- name｜action｜status」里取工具名（判"动过文件"门控用）。
fn tool_name_of_line(line: &str) -> &str {
    line.strip_prefix("- ")
        .and_then(|rest| rest.split('｜').next())
        .unwrap_or("")
        .trim()
}

/// 本轮工具记录：从 events 表倒着取最近 N 条（DB 是唯一事实源，不靠内存态）。
async fn recent_tools(state: &AppState, session_id: &str) -> Vec<String> {
    let rows = sqlx::query_scalar::<_, String>(
        "SELECT payload_json FROM events WHERE session_id = ? AND kind = 'tool' \
         ORDER BY id DESC LIMIT ?",
    )
    .bind(session_id)
    .bind(TOOL_FEED_EVENTS)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    let mut out: Vec<String> = Vec::new();
    for raw in rows.into_iter().rev() {
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(arr) = v.get("tools").and_then(|t| t.as_array()) else {
            continue;
        };
        for t in arr {
            let status = t.get("status").and_then(|s| s.as_str()).unwrap_or("");
            // 只取 done 拍：running 拍和 done 拍是同一个调用的两拍，重复占额度
            if status == "running" {
                continue;
            }
            let name = t.get("name").and_then(|n| n.as_str()).unwrap_or("?");
            let action = t
                .get("action")
                .or_else(|| t.get("reason"))
                .and_then(|a| a.as_str())
                .unwrap_or("");
            out.push(format!("- {name}｜{action}｜{status}"));
        }
    }
    out
}

/// 已有技能清单（名 + 一句话）：复盘拿它判重——同类就补，**不新建**（"补维度不新建"纪律）
fn known_skill_names() -> Vec<String> {
    let root = crate::routes::skills::skills_root();
    let Ok(rd) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut v = Vec::new();
    for e in rd.flatten() {
        let Ok(raw) = std::fs::read_to_string(e.path().join("SKILL.md")) else {
            continue;
        };
        let (name, desc, _cat, _body) = crate::routes::skills::parse_skill_md(&raw);
        if name.is_empty() {
            continue;
        }
        v.push(if desc.is_empty() {
            name
        } else {
            format!("{name}（{desc}）")
        });
    }
    v
}

fn build_brief(user_input: &str, answer: &str, tools: &[String], known: &[String]) -> String {
    let head: String = answer.chars().take(ANSWER_FEED).collect();
    format!(
        "## 用户最初要什么\n{user_input}\n\n\
         ## 这轮干了什么（按时间）\n{}\n\n\
         ## 最终结论（截断）\n{head}\n\n\
         ## 已有技能（有同类就填 merge_into 补它，别新建）\n{}\n\n\
         按系统提示输出 JSON。",
        tools.join("\n"),
        known.join("\n")
    )
}

/// 从模型输出里抠出候选：模型常用 ```json 包裹或前后带话 → 取最外层 {…} 再解析。
pub fn parse_candidates(raw: &str) -> Vec<Value> {
    let t = raw.trim();
    let (Some(start), Some(end)) = (t.find('{'), t.rfind('}')) else {
        return Vec::new();
    };
    if end <= start {
        return Vec::new();
    }
    let Ok(obj) = serde_json::from_str::<Value>(&t[start..=end]) else {
        return Vec::new();
    };
    let Some(arr) = obj.get("items").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter(|it| {
            let ok_type = matches!(
                it.get("type").and_then(|v| v.as_str()),
                Some("skill") | Some("memory") | Some("rule")
            );
            let text_of = |k: &str| {
                it.get(k)
                    .and_then(|v| v.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
            };
            ok_type && text_of("name") && text_of("summary") && text_of("evidence")
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_json() {
        let raw = r#"{"items":[{"type":"skill","name":"x","summary":"s","evidence":"e"}]}"#;
        assert_eq!(parse_candidates(raw).len(), 1);
    }

    #[test]
    fn parses_fenced_json_with_chatter() {
        let raw = "好的，这是结果：\n```json\n{\"items\":[{\"type\":\"memory\",\"name\":\"m\",\"summary\":\"s\",\"evidence\":\"e\"}]}\n```\n以上";
        assert_eq!(parse_candidates(raw).len(), 1);
    }

    #[test]
    fn drops_items_without_evidence() {
        // 防注水核心：没证据的经验一律丢弃
        let raw = r#"{"items":[
            {"type":"skill","name":"有证据","summary":"s","evidence":"工具 run 第 3 步"},
            {"type":"skill","name":"没证据","summary":"s"},
            {"type":"瞎写","name":"类型不合法","summary":"s","evidence":"e"}
        ]}"#;
        let v = parse_candidates(raw);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].get("name").and_then(|x| x.as_str()), Some("有证据"));
    }

    #[test]
    fn gate_allows_diagnostic_rounds_without_file_writes() {
        let diag = ["- read｜读取｜success".to_string(), "- search｜搜索｜success".to_string()];
        let long_answer = "结".repeat(130);
        // 纯诊断轮：动读工具、没写文件、回答够长 ⇒ 该复盘
        assert!(worth_reviewing(5, &long_answer, &diag));
        // 回答太短（空泛结论）⇒ 不值得
        assert!(!worth_reviewing(5, &"好的".repeat(20), &diag));
        // 工具太少 ⇒ 不值得，哪怕回答长
        assert!(!worth_reviewing(2, &long_answer, &diag));
    }

    #[test]
    fn gate_allows_short_answer_when_file_was_written() {
        let wrote = ["- write｜写入｜success".to_string()];
        let ok_answer = "已完成修改并记录".repeat(12);
        assert!(worth_reviewing(4, &ok_answer, &wrote));
        assert!(!worth_reviewing(4, &ok_answer, &[]));
    }

    #[test]
    fn parses_tool_name_from_display_line() {
        assert_eq!(tool_name_of_line("- write｜写入｜success"), "write");
        assert_eq!(tool_name_of_line("- read｜读取｜success"), "read");
        assert_eq!(tool_name_of_line("- modify｜编辑｜success"), "modify");
        assert_eq!(tool_name_of_line("garbage"), "");
    }

    #[test]
    fn returns_empty_on_garbage() {
        assert!(parse_candidates("这段话里没有 JSON").is_empty());
        assert!(parse_candidates("").is_empty());
    }
}
