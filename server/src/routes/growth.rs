//! 养成层（P4）：候选经验的「采纳 / 忽略」与上下文占比。
//!
//! 三条边界：
//! 1. **采纳是人的动作**。这里不做任何自动写入——候选由复盘产出，落库后停在 pending，
//!    必须由界面上的点击触发。Agent 不能自己改自己的卡，也不能自己给自己加技能。
//! 2. **落盘只有一份实现**。技能写盘复用 `skills::write_absorbed_skill`，记忆复用
//!    `repos::remember`；本模块只负责"决定 + 记账"，不另写一套 IO。
//! 3. **占比用实数**。数据来自每轮真正发出去的那一帧（`ctx.snapshot`），不是估算模型。

use crate::agent::evolution::{self, Candidate};
use crate::agent::persona::{self, card};
use crate::db::repos;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde_json::{json, Value};

const LIST_LIMIT: i64 = 100;
const SNAPSHOT_FEED: i64 = 40;
const SERIES_LIMIT: usize = 12;

// ── 候选 ──

/// GET /api/sessions/{id}/evolution —— 这个任务的候选账（待定在前）
pub async fn list_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    if repos::get_session(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("会话 {id} 不存在")));
    }
    let rows = evolution::list_by_session(&state.pool, &id, LIST_LIMIT).await?;
    Ok(Json(json!({
        "candidates": rows,
        "pending": rows.iter().filter(|c| c.status == "pending").count(),
        "adopted": rows.iter().filter(|c| c.status == "adopted").count(),
    })))
}

/// GET /api/evolution/pending —— 全库待定（工作台卡片）
pub async fn list_pending(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let rows = evolution::pending(&state.pool, 50).await?;
    let adopted = evolution::recently_adopted(&state.pool, 8).await?;
    Ok(Json(json!({"candidates": rows, "recent_adopted": adopted})))
}

/// POST /api/evolution/{id}/adopt
///
/// 采纳 = 真的写进技能库 / 记忆，然后把这行标成 adopted 并记下落点（adopted_ref）。
/// 顺序：**先落盘、后改状态**。反过来的话，写盘失败会留下一条"已采纳但找不到"的账。
pub async fn adopt(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let c = evolution::get(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("候选 {id} 不存在")))?;
    if c.status != "pending" {
        return Err(AppError::Validation(format!(
            "这条候选已经处理过（{}）",
            if c.status == "adopted" { "已采纳" } else { "已忽略" }
        )));
    }

    let adopted_ref = match c.kind.as_str() {
        "skill" => adopt_skill(&c)?,
        "memory" => adopt_memory(&state, &c).await?,
        "rule" => adopt_rule(&state, &c).await?,
        other => return Err(AppError::Validation(format!("未知候选类型 `{other}`"))),
    };

    if !evolution::decide(&state.pool, id, "adopted", &adopted_ref).await? {
        // 并发点了两次：第一次已经写进去了，第二次不该再写一遍。
        return Err(AppError::Validation("这条候选刚刚已被处理".into()));
    }
    // 采纳即入「主动命中池」：上面写的是技能/记忆/口径（被动索引，等模型自己想起来用）；
    // 这里同步写一条 experience 规则——每轮拼上下文时按当轮原话主动勾起，命中才注入、
    // 不常驻、不会被几十轮聊没。失败只留痕：采纳本身已经落盘，不能被命中池写入拖挂。
    // 触发词自动从「名字 + 一句话总结 + 证据」抽（英文词 + 中文 3-gram），不额外调 LLM。
    if let Err(e) = feed_experience(&state.pool, &c).await {
        tracing::warn!(candidate = id, error = %e, "经验入主动命中池失败（采纳本身已生效）");
    }
    // 沉淀归项目组：skill/rule 类候选采纳后，直接并入所属项目的「项目总纲」
    // （`<项目根>/.real/PROJECT.md`），之后在该项目里每轮自动注入——零调用、不用再读技能。
    if let Err(e) = promote_project_rules(&state.pool, &c).await {
        tracing::warn!(candidate = id, error = %e, "沉淀并入项目总纲失败（采纳本身已生效）");
    }
    tracing::info!(candidate = id, kind = %c.kind, target = %adopted_ref, "候选经验已采纳");
    Ok(Json(json!({
        "ok": true, "status": "adopted", "kind": c.kind, "adopted_ref": adopted_ref,
    })))
}

/// 采纳的经验同步进 `experience_rules`（每轮按原话主动命中的那条池子）。
/// 正文用 name+summary（≤240，experience::add 自己会截），触发词用已抽好的关键词；
/// 一条候选只入一次：按「来源=候选#id」幂等检查，重复点击也不会堆两条规则。
async fn feed_experience(pool: &sqlx::SqlitePool, c: &Candidate) -> AppResult<()> {
    let source = format!("候选#{}", c.id);
    if crate::agent::experience::list(pool)
        .await
        .iter()
        .any(|e| e.source == source)
    {
        return Ok(());
    }
    let text = if c.body.trim().is_empty() {
        format!("{}：{}", c.name.trim(), c.summary.trim())
    } else {
        // 正文较长时仍带名字前缀——命中池那一行要能一眼看出是哪条经验。
        format!("{}：{}", c.name.trim(), c.body.trim())
    };
    let mut triggers: Vec<String> = vec![c.name.trim().to_string()];
    triggers.extend(crate::agent::memory::theme::extract_keywords(&format!(
        "{} {} {}",
        c.name, c.summary, c.evidence
    )));
    // 去重 + 限长（关键词会很多，全塞进去会把每条触发词数组撑大；30 个足够覆盖）。
    let mut seen = std::collections::HashSet::new();
    triggers.retain(|t| !t.is_empty() && seen.insert(t.clone()));
    triggers.truncate(30);
    crate::agent::experience::add(pool, &text, triggers, &source, None).await?;
    Ok(())
}

/// 把采纳的 skill / rule 沉淀**归到项目组**：按候选所属会话工作区（没有就按项目名录匹配
/// 候选名+证据文本）找到项目根，写进 `<项目根>/.real/PROJECT.md` 的 `## <名字>（沉淀）` 小节。
/// 幂等（同标题跳过）；memory 类事实不进总纲。
async fn promote_project_rules(
    pool: &sqlx::SqlitePool,
    c: &Candidate,
) -> AppResult<()> {
    if !matches!(c.kind.as_str(), "skill" | "rule") {
        return Ok(());
    }
    let ws = match repos::get_session_workspace(pool, &c.session_id).await? {
        Some(w) if !w.trim().is_empty() => w,
        _ => match crate::agent::memory::project_registry::lookup(
            pool,
            &format!("{} {}", c.name, c.evidence),
        )
        .await
        {
            Some((p, _)) => p,
            None => return Ok(()),
        },
    };
    let ws = crate::path::normalize_workspace(&ws);
    if ws.is_empty() {
        return Ok(());
    }
    let body = if c.body.trim().is_empty() {
        c.summary.trim()
    } else {
        c.body.trim()
    };
    if body.is_empty() {
        return Ok(());
    }
    let title = format!("{}（沉淀）", c.name.trim());
    let written = crate::agent::memory::project_rules::append_section(&ws, &title, body)
        .map_err(AppError::Validation)?;
    if written {
        tracing::info!(candidate = c.id, workspace = %ws, "沉淀已并入项目总纲（零调用常驻）");
    }
    Ok(())
}

/// 技能：新建或并入已有（与「写入技能库」按钮同一条实现）
fn adopt_skill(c: &Candidate) -> AppResult<String> {
    let body = if c.body.trim().is_empty() {
        c.summary.trim().to_string()
    } else {
        c.body.trim().to_string()
    };
    let prompt = format!("{body}\n\n> 证据：{}", c.evidence.trim());
    let v = crate::routes::skills::write_absorbed_skill(
        &c.name,
        &c.summary,
        &prompt,
        Some(c.category.as_str()),
        Some(c.merge_into.as_str()),
    )?;
    let target = v
        .get("merged_into")
        .or_else(|| v.get("created"))
        .and_then(|x| x.as_str())
        .unwrap_or(&c.name)
        .to_string();
    Ok(target)
}

/// 记忆：写 `memories`（scope=workspace、record_type=conclusion、键前缀 `agent:<id>/`）。
///
/// 前缀不是装饰：同一台机器上多个 Agent 的记忆共用一张表，靠键前缀区分归属；
/// 注入侧按 conclusion 型跨会话带出，这条经验才真的"下次还记得"。
async fn adopt_memory(state: &AppState, c: &Candidate) -> AppResult<String> {
    write_memory_candidate(
        &state.pool,
        &c.session_id,
        &c.agent_id,
        &c.name,
        &c.summary,
        &c.evidence,
    )
    .await
}

/// 口径：追加进这个 Agent 的卡（`## 我的口径`）。
///
/// 为什么落在卡里而不是记忆里：卡是**每轮都进前缀**的那一段，口径必须每轮都生效；
/// 记忆是"续接任务时带出来"，拿它存规矩会时灵时不灵。
/// 改卡仍然守着那条纪律——**只有人点采纳才会写**，Agent 不能自己改自己的卡。
async fn adopt_rule(state: &AppState, c: &Candidate) -> AppResult<String> {
    let agent = if c.agent_id.trim().is_empty() { "real" } else { c.agent_id.trim() };
    if repos::get_agent(&state.pool, agent).await?.is_none() {
        return Err(AppError::Validation(format!(
            "Agent `{agent}` 不存在：口径要写进一张真实的卡，不能凭空建"
        )));
    }
    // 完整表述优先用 body；只有一句话的候选就写那一句
    let text = if c.body.trim().is_empty() {
        c.summary.trim()
    } else {
        c.body.trim()
    };
    // 先在内存里算好新卡：已经写过就**不存档、不落盘**（幂等点击不该多出一条修订史）
    let old = persona::read_raw(agent).ok_or_else(|| {
        AppError::Validation(format!("Agent `{agent}` 的卡文件不存在，口径无处可写"))
    })?;
    let (new_raw, already) =
        persona::append_rule_to_raw(&old, text).map_err(AppError::Validation)?;
    if already {
        return Ok(format!("card:{agent}/我的口径（已在）"));
    }
    // 写之前留旧版（失败不挡路，但留痕）：口径可以改错，必须能退回去
    if let Err(e) = persona::snapshot(agent) {
        tracing::warn!(agent = %agent, error = %e, "写口径前存档失败（修订史缺这一笔）");
    }
    let parsed = persona::save(agent, &new_raw).map_err(AppError::Validation)?;
    // 文件是真相源，索引跟着回写；漏了这一步，下次读列表会以为卡被手改过
    repos::upsert_agent(
        &state.pool,
        agent,
        &parsed.name,
        &parsed.role,
        &parsed.avatar,
        &parsed.model,
        &card::hash(&new_raw),
    )
    .await?;
    Ok(format!("card:{agent}/我的口径"))
}

/// 记忆候选的落盘实现（独立出来是为了能直接测：不经过 HTTP，也不碰真实数据根）。
pub(crate) async fn write_memory_candidate(
    pool: &sqlx::SqlitePool,
    session_id: &str,
    agent_id: &str,
    name: &str,
    summary: &str,
    evidence: &str,
) -> AppResult<String> {
    let agent = if agent_id.trim().is_empty() { "real" } else { agent_id.trim() };
    let key = format!("agent:{agent}/{name}");
    // 读不到工作区就打空锚：记忆写进"无锚"命名空间，而不是静默丢掉这次采纳。
    // 但**读失败**要往上抛 —— 那是数据库问题，不该被当成"这个任务没工作区"。
    let ws = repos::get_session_workspace(pool, session_id)
        .await?
        .unwrap_or_default();
    let value = format!("{}\n证据：{}", summary.trim(), evidence.trim());
    repos::remember(pool, &ws, session_id, &key, &value, "conclusion", 8).await?;
    Ok(key)
}

/// POST /api/evolution/{id}/reject —— 忽略：只改状态，不删行（下次复盘知道这条被否过）
pub async fn reject(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let c = evolution::get(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("候选 {id} 不存在")))?;
    if c.status != "pending" {
        return Err(AppError::Validation("这条候选已经处理过".into()));
    }
    if !evolution::decide(&state.pool, id, "rejected", "").await? {
        return Err(AppError::Validation("这条候选刚刚已被处理".into()));
    }
    Ok(Json(json!({"ok": true, "status": "rejected"})))
}

// ── 上下文占比 ──

/// GET /api/sessions/{id}/context-usage
///
/// 每轮请求前，编排层把这一帧按段拆好落成 `ctx.snapshot`。这里只做两件事：
/// 取最近若干帧、把字节换成占比。**不做 token 估算**——要 token 就看 `usage`（真实回执）。
pub async fn context_usage(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let s = repos::get_session(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("会话 {id} 不存在")))?;

    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT payload_json, created_at FROM events \
         WHERE session_id = ?1 AND kind = 'ctx.snapshot' ORDER BY id DESC LIMIT ?2",
    )
    .bind(&id)
    .bind(SNAPSHOT_FEED)
    .fetch_all(&state.pool)
    .await?;

    // 最近的一帧 = 界面主视图；其余倒成时间序给一条趋势。
    // 解析失败的帧跳过（一帧坏数据不该让整个面板打不开），但不许静默——
    // 全都坏掉时界面会显示"还没跑过一轮"，那是一句假话。
    let total_rows = rows.len();
    let mut series: Vec<Value> = rows
        .iter()
        .filter_map(|(raw, at)| {
            let p = serde_json::from_str::<Value>(raw).ok()?;
            let seg = segments(&p);
            Some(json!({
                "at": at,
                "total_bytes": total_of(&seg),
                "segments": seg,
            }))
        })
        .collect();
    if series.len() < total_rows {
        tracing::warn!(
            session = %id, bad = total_rows - series.len(), ok = series.len(),
            "上下文快照有解析失败的帧（已跳过）"
        );
    }
    series.truncate(SERIES_LIMIT);
    series.reverse();

    let latest = series.last().cloned().unwrap_or(Value::Null);

    // 真实回执（最近一轮）：用来对照"字节拆出来的比例"和"实际 prompt token"
    let usage = sqlx::query_scalar::<_, String>(
        "SELECT payload_json FROM events WHERE session_id = ?1 AND kind = 'llm.usage' \
         ORDER BY id DESC LIMIT 1",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    .map(|u| {
        json!({
            "input": u.get("input"),
            "cached": u.get("cached"),
            "output": u.get("output"),
        })
    });

    let window = crate::pricing::model_price(s.model.as_deref().unwrap_or(""))
        .map(|p| p.context_window);

    Ok(Json(json!({
        "latest": latest,
        "series": series,
        "usage": usage,
        "context_window": window,
        "model": s.model,
    })))
}

/// 拆段：键固定，前端只管显示与着色（顺序就是堆叠顺序）。
fn segments(p: &Value) -> Vec<Value> {
    let n = |k: &str| p.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
    let raw = [
        ("shared_prefix", n("instructions_bytes")),
        ("tools", n("tools_bytes")),
        ("history", n("messages_bytes")),
        ("tool_output", n("tool_output_bytes")),
        ("reasoning", n("reasoning_bytes")),
        ("call_defs", n("call_def_bytes")),
    ];
    let total: u64 = raw.iter().map(|(_, b)| b).sum();
    raw.iter()
        .map(|(k, b)| {
            json!({
                "key": k,
                "bytes": b,
                "share": if total == 0 { 0.0 } else { *b as f64 / total as f64 },
            })
        })
        .collect()
}

fn total_of(seg: &[Value]) -> u64 {
    seg.iter()
        .filter_map(|s| s.get("bytes").and_then(|v| v.as_u64()))
        .sum()
}

/// GET /api/growth/profile —— 「像你几分」：把已经固化下来的"你的成分"摊开。
///
/// 不造一个假的百分比总分。四个实数各自说话：采纳了多少条、卡里写了几条口径、
/// 几段语料、最近一轮上下文里"你的那段前缀"占多少。
pub async fn profile(State(state): State<AppState>) -> AppResult<Json<Value>> {
    // 已采纳按类型分
    let mut adopted = serde_json::Map::new();
    for (kind, n) in sqlx::query_as::<_, (String, i64)>(
        "SELECT kind, COUNT(*) FROM evolution_candidates WHERE status = 'adopted' GROUP BY kind",
    )
    .fetch_all(&state.pool)
    .await?
    {
        adopted.insert(kind, json!(n));
    }
    let pending: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM evolution_candidates WHERE status = 'pending'",
    )
    .fetch_one(&state.pool)
    .await?;
    let rejected: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM evolution_candidates WHERE status = 'rejected'",
    )
    .fetch_one(&state.pool)
    .await?;

    // 每个身份：卡里写了多少条口径、几段语料
    let agents = repos::list_agents(&state.pool).await?;
    let mut agent_rows = Vec::new();
    for a in &agents {
        let (rules, voice, chars) = persona::card_stats(&a.id).unwrap_or((0, 0, 0));
        agent_rows.push(json!({
            "id": a.id, "name": a.name, "enabled": a.enabled != 0,
            "rules": rules, "voice": voice, "card_chars": chars,
        }));
    }

    // 记忆：只数"属于某个 Agent"的那些（键前缀 agent:）
    let agent_memories: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM memories WHERE key LIKE 'agent:%'",
    )
    .fetch_one(&state.pool)
    .await?;

    // 技能：总数与启用数（老技能默认开，逐个问 is_enabled，别只看 state 表）
    let mut skills_total = 0usize;
    let mut skills_on = 0usize;
    if let Ok(rd) = std::fs::read_dir(crate::routes::skills::skills_root()) {
        for e in rd.flatten() {
            let Ok(raw) = std::fs::read_to_string(e.path().join("SKILL.md")) else { continue };
            let (name, _, _, _) = crate::routes::skills::parse_skill_md(&raw);
            if name.is_empty() {
                continue;
            }
            skills_total += 1;
            if crate::skills::market::is_enabled(&state.pool, &name).await.unwrap_or(false) {
                skills_on += 1;
            }
        }
    }

    // 前缀占比：最近一轮真正发出去的帧 —— "你的规矩/记忆/技能"占整帧多少
    let last_snapshot: Option<String> = sqlx::query_scalar(
        "SELECT payload_json FROM events WHERE kind = 'ctx.snapshot' ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await?;
    let prefix = last_snapshot
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|p| {
            let n = |k: &str| p.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
            let ins = n("instructions_bytes");
            let total = ins
                + n("tools_bytes")
                + n("messages_bytes")
                + n("tool_output_bytes")
                + n("reasoning_bytes")
                + n("call_def_bytes");
            (total > 0).then(|| json!({ "bytes": ins, "total": total, "share": ins as f64 / total as f64 }))
        });

    Ok(Json(json!({
        "adopted": adopted,
        "pending": pending,
        "rejected": rejected,
        "agents": agent_rows,
        "memories": { "agent": agent_memories },
        "skills": { "total": skills_total, "enabled": skills_on },
        "prefix": prefix,
    })))
}

#[cfg(test)]
#[path = "growth_tests.rs"]
mod growth_tests;
