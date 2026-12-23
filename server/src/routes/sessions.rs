//! 会话 CRUD（多任务/多会话管理）

use crate::db::repos;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
pub struct CreateSessionReq {
    #[serde(default = "default_title")]
    pub title: String,
    #[serde(default)]
    pub system_prompt: String,
    /// (可选)显式绑定工作区；缺省回退 settings default_workspace
    #[serde(default)]
    pub workspace: String,
    /// (可选)绑定哪个 Agent；空 = 默认人格（与 0021 之前的行为逐字节一致）
    #[serde(default)]
    pub agent_id: String,
}

/// reasoning 事件历史回放聚合（适配增量协议）
pub(crate) fn sample_reasoning_spanned(
    events: Vec<repos::EventRow>,
) -> Vec<(repos::EventRow, i64, i64)> {
    let mut out: Vec<(repos::EventRow, i64, i64)> = Vec::with_capacity(events.len());
    for e in events {
        if e.kind == "reasoning" {
            let txt = serde_json::from_str::<serde_json::Value>(&e.payload_json)
                .ok()
                .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(str::to_string))
                .unwrap_or_default();
            if txt.trim().is_empty() {
                continue;
            }
            if let Some((last, _from, to)) = out.last_mut() {
                if last.kind == "reasoning" {
                    let last_txt =
                        serde_json::from_str::<serde_json::Value>(&last.payload_json)
                            .ok()
                            .and_then(|v| {
                                v.get("text").and_then(|t| t.as_str()).map(str::to_string)
                            })
                            .unwrap_or_default();
                    // 旧累计全文残留：后一条含前一条全文 → 替换
                    if txt.starts_with(&last_txt) && txt.len() > last_txt.len() {
                        *to = e.id;
                        *last = e;
                        continue;
                    }
                    // 增量碎片（新协议）：拼接还原全文
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&last.payload_json) {
                        if let Some(t) = v.get("text").and_then(|x| x.as_str()) {
                            let merged = format!("{}{}", t, txt);
                            last.payload_json = serde_json::json!({ "text": merged }).to_string();
                            *to = e.id;
                            continue;
                        }
                    }
                }
            }
            // 先取 id 再 move（EventRow 无 Copy，同表达式内先 move 后取字段会编译错）
            let (from, to) = (e.id, e.id);
            out.push((e, from, to));
        } else {
            let (from, to) = (e.id, e.id);
            out.push((e, from, to));
        }
    }
    out
}

/// 兼容包装：只要聚合后的行（不含 span 信息）
pub(crate) fn sample_reasoning_events(events: Vec<repos::EventRow>) -> Vec<repos::EventRow> {
    sample_reasoning_spanned(events)
        .into_iter()
        .map(|(e, _from, _to)| e)
        .collect()
}

fn default_title() -> String {
    "新任务".to_string()
}

// ---- 任务中插话（0026）：忙时不拒收，入队等轮边界注入 ----

#[derive(Debug, Deserialize)]
pub struct InterjectBody {
    pub text: String,
    #[serde(default = "default_interject_mode")]
    pub mode: String,
    /// 任务运行中插话也可以带附件（截图/文档）：与普通发送共用同一套处理，
    /// 轮边界注入时把图片块一并送进模型。旧客户端不传 = None，行为不变。
    #[serde(default)]
    pub attachments: Option<Vec<crate::routes::chat::AttachmentInput>>,
}
fn default_interject_mode() -> String {
    "append".into()
}

pub async fn interject(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<InterjectBody>,
) -> AppResult<Json<Value>> {
    repos::get_session(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("会话 {id} 不存在")))?;
    let text = crate::routes::chat::sanitize_user_input(&req.text).trim().to_string();
    if req.mode != "append" && req.mode != "interrupt" {
        return Err(AppError::Validation(
            "mode 仅支持 append（追加）/interrupt（停下换活）".into(),
        ));
    }
    // 任务其实已经结束（前端还停在 busy 上、或 status 是 planning/blocked 等非 done 终态）：
    // 插话队列没有 workflow 去消费，写进去只会等到下次发新消息时被当「过期插话」作废。
    // 明确回 running=false，让客户端把这句话当普通新消息发出去、开新一轮。
    if !state.has_active_run(&id) {
        return Ok(Json(json!({"ok": true, "running": false, "queued": 0})));
    }
    // 附件处理与普通发送同一实现（落盘/压缩/生成 meta+blocks+ctx）。
    let crate::routes::chat::ProcessedAttachments { attach_meta, image_blocks, mut attach_ctx } =
        match &req.attachments {
            Some(atts) if !atts.is_empty() => {
                crate::routes::chat::process_attachments(&state, &id, atts).await
            }
            _ => crate::routes::chat::ProcessedAttachments {
                attach_meta: Vec::new(),
                image_blocks: Vec::new(),
                attach_ctx: Vec::new(),
            },
        };
    // 纯图无字合法（与普通发送一致）；文字与附件皆空才拒。
    if text.is_empty() && attach_meta.is_empty() {
        return Err(AppError::Validation("插话内容不能为空".into()));
    }
    let display = if text.is_empty() {
        crate::routes::chat::attachment_placeholder(&attach_meta)
    } else {
        text
    };
    // 视觉模型校验（同 chat）：模型不支持图片时明确告知「看不到、不要 read」。
    let vision_model_name = state.effective_model(&id).await;
    let is_vision = crate::model::catalog::model_vision(&vision_model_name);
    if !is_vision && !image_blocks.is_empty() {
        attach_ctx.push(format!(
            "⚠️ 用户本轮插话附了 {} 张图片，但当前模型（{}）不支持图片输入——这些图片你看不到，\
也**不要用 read 去读**（read 是文本读取器，只会把像素读成乱码）。\
请明确告诉用户：图片没有被读取，需要切换到支持看图的模型，或请用户用文字描述图中内容。",
            image_blocks.len(),
            vision_model_name
        ));
    }
    let att_json = if attach_meta.is_empty() {
        None
    } else {
        Some(
            json!({
                "meta": attach_meta,
                "blocks": if is_vision { image_blocks } else { Vec::new() },
                "ctx": attach_ctx,
            })
            .to_string(),
        )
    };
    // 插话先入队（pending）；真正注入时由 workflow 排空、落 messages 行并回填 message_id
    // （那条消息带 interjection 标记；取消时由 cancel_pending_interjections 一并作废）。
    repos::insert_interjection(&state.pool, &id, &display, &req.mode, None, att_json.as_deref())
        .await?;
    let queued = repos::count_pending_interjections(&state.pool, &id).await?;
    Ok(Json(json!({"ok": true, "running": true, "queued": queued})))
}

#[derive(Debug, Deserialize)]
pub struct InterjectQuery {
    #[serde(default)]
    pub status: String,
}

pub async fn interjections(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<InterjectQuery>,
) -> AppResult<Json<Value>> {
    let rows = repos::list_interjections(&state.pool, &id, Some(q.status).filter(|s| !s.is_empty()))
        .await?;
    Ok(Json(json!({"interjections": rows})))
}

/// 上下文续跑：新建同工作区/模型/Agent 的会话（新上下文）+ 交接消息 + 立刻启动一轮。
pub async fn ralph_reset(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let (new_id, run_id, seed) = crate::agent::memory::ralph::reset(&state, &id).await?;
    Ok(Json(crate::agent::memory::ralph::resp_json(&new_id, &run_id, &seed)))
}

pub async fn create(
    State(state): State<AppState>,
    Json(req): Json<CreateSessionReq>,
) -> AppResult<Json<Value>> {
    // 未传 system_prompt 时使用运行时设置的默认提示词
    let system_prompt = if req.system_prompt.trim().is_empty() {
        state.settings.read().await.default_system_prompt.clone()
    } else {
        req.system_prompt.clone()
    };
    // （删外部验收）：会话不再携带验收命令——验收由模型自己跑、自己判。
    let mut session = repos::create_session(&state.pool, &req.title, &system_prompt).await?;
    // 新任务从「最近一次选择」的模型起步（C 方案）：它只是这一行的初值，不是全局默认。
    // 没有记录（首次使用）就留 NULL —— 继续跟随 settings.model 这个默认值。
    if let Ok(Some(recent)) = repos::get_setting(&state.pool, "recent_model").await {
        let recent = recent.trim().to_string();
        if !recent.is_empty() {
            repos::set_session_model(&state.pool, &session.id, Some(recent.as_str())).await?;
            session.model = Some(recent);
        }
    }
    let mut ws = req.workspace.trim().to_string();
    if ws.is_empty() {
        ws = repos::get_setting(&state.pool, "default_workspace")
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
    }
    if !ws.is_empty() {
        let _ = repos::set_session_workspace(&state.pool, &session.id, ws.trim()).await;
    }
    // Agent 绑定：只认已登记的 id（写错不静默忽略——否则界面上会显示成"默认人格"，查起来最费劲）
    let agent_id = req.agent_id.trim();
    if !agent_id.is_empty() {
        let row = repos::get_agent(&state.pool, agent_id)
            .await?
            .ok_or_else(|| AppError::Validation(format!("Agent `{agent_id}` 不存在")))?;
        if row.enabled == 0 {
            return Err(AppError::Validation(format!("Agent `{agent_id}` 已停用")));
        }
        repos::set_session_agent(&state.pool, &session.id, agent_id).await?;
        let _ = repos::touch_agent_active(&state.pool, agent_id).await;
        session.agent_id = agent_id.to_string();
    }
    tracing::info!(session = %session.id, "会话已创建");
    Ok(Json(json!({"session": session})))
}

/// PATCH /api/sessions/{id} — 改名 / 更新系统提示词（运行时设置与改名持久化）
#[derive(Debug, Deserialize)]
pub struct UpdateSessionReq {
    pub title: Option<String>,
    pub system_prompt: Option<String>,
    /// 换 Agent（空串 = 解绑，回默认人格）
    pub agent_id: Option<String>,
}

pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateSessionReq>,
) -> AppResult<Json<Value>> {
    if req.title.is_none() && req.system_prompt.is_none() && req.agent_id.is_none() {
        return Err(AppError::Validation(
            "至少提供 title / system_prompt / agent_id 之一".into(),
        ));
    }
    let title = req
        .title
        .as_deref()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty());
    let sp = req.system_prompt.as_deref();
    let mut updated = repos::update_session(&state.pool, &id, title, sp)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("会话 {id} 不存在")))?;
    // 用户这次显式改了名字 → 上锁：自动命名与话题漂移一律不得再覆盖（0026 迁移）。
    if title.is_some() {
        repos::mark_title_manual(&state.pool, &id).await?;
        updated = repos::get_session(&state.pool, &id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("会话 {id} 不存在")))?;
    }
    // 换 Agent：只认已启用的 id（空串 = 解绑）
    if let Some(aid) = req.agent_id.as_deref() {
        let aid = aid.trim();
        if !aid.is_empty() {
            let row = repos::get_agent(&state.pool, aid)
                .await?
                .ok_or_else(|| AppError::Validation(format!("Agent `{aid}` 不存在")))?;
            if row.enabled == 0 {
                return Err(AppError::Validation(format!("Agent `{aid}` 已停用")));
            }
        }
        repos::set_session_agent(&state.pool, &id, aid).await?;
        if !aid.is_empty() {
            let _ = repos::touch_agent_active(&state.pool, aid).await;
        }
        // 重新取一次：`update_session` 里的 get 发生在绑定之前，直接返回会把**上一任**回给界面
        // （表现为"换人后界面要刷新两次才对"，最难查的那种）。
        updated = repos::get_session(&state.pool, &id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("会话 {id} 不存在")))?;
    }
    tracing::info!(session = %id, title = ?title, "会话已更新");
    Ok(Json(json!({"session": updated})))
}

pub async fn list(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let sessions = repos::list_sessions(&state.pool).await?;
    // 每会话的记忆共享覆盖（session_memory_scopes）：有覆盖才带出来，没有的字段缺省
    let scopes = repos::session_memory_scopes(&state.pool).await;
    let sessions: Vec<Value> = sessions
        .into_iter()
        .map(|s| {
            let mut v = serde_json::to_value(&s).unwrap_or_else(|_| json!({}));
            if let Some(m) = scopes.get(&s.id) {
                v["memory_scope"] = json!(m);
            }
            v
        })
        .collect();
    Ok(Json(json!({"sessions": sessions})))
}

#[derive(Debug, serde::Deserialize)]
pub struct MemoryScopeReq {
    /// "shared" | "session" | ""（清除覆盖，回到跟随全局）
    pub mode: String,
}

/// POST /api/sessions/{id}/memory_scope —— 会话列表右键「共享/不共享」。
pub async fn set_memory_scope(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<MemoryScopeReq>,
) -> AppResult<Json<Value>> {
    let mode = req.mode.trim();
    if !matches!(mode, "shared" | "session" | "") {
        return Err(AppError::Validation("mode 必须是 shared / session / 空串".into()));
    }
    repos::set_session_memory_scope(&state.pool, &id, mode).await?;
    Ok(Json(json!({ "ok": true, "mode": mode })))
}

/// 面板每批事件条数（首屏与"加载更早"共用）。
const EVENTS_PAGE: i64 = 10_000;

/// 事件行 → 前端契约 JSON。详情接口与"加载更早"端点共用同一次转换，
fn events_to_json(rows: Vec<repos::EventRow>, skeleton: bool) -> Vec<serde_json::Value> {
    sample_reasoning_spanned(rows)
        .into_iter()
        .map(|(e, from, to)| {
            let mut payload = serde_json::from_str::<serde_json::Value>(&e.payload_json)
                .unwrap_or_else(|_| json!({}));
            // 骨架回放：思考全文替换为占位（长度 + 预览 + seq 区间），其余事件原样
            if skeleton && e.kind == "reasoning" {
                let text = payload
                    .get("text")
                    .and_then(|t| t.as_str())
                    .unwrap_or_default();
                let chars: Vec<char> = text.chars().collect();
                let mut preview: String = chars.iter().take(120).collect();
                if chars.len() > 120 {
                    preview.push('…');
                }
                payload = json!({
                    "omitted": true,
                    "len": chars.len(),
                    "preview": preview,
                    "from": from,
                    "to": to,
                });
            }
            json!({"seq": e.id, "kind": e.kind, "payload": payload, "ts": e.created_at})
        })
        .collect()
}

/// GET /api/sessions/{id} 查询参数
#[derive(Debug, Deserialize)]
pub struct SessionQuery {
    /// skeleton=true：骨架回放（会话加载提速）——思考全文不随响应下发，
    #[serde(default, deserialize_with = "crate::sse::parse_bool_loose")]
    pub skeleton: Option<bool>,

    /// events=0：不返回 events 数组（冷启动减负）——前端重建会话过程区已
    #[serde(default, deserialize_with = "crate::sse::parse_bool_loose")]
    pub events: Option<bool>,
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<SessionQuery>,
) -> AppResult<Json<Value>> {
    let session = repos::get_session(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("会话 {id} 不存在")))?;
    let messages = repos::list_messages(&state.pool, &id).await?;
    let tool_calls = repos::list_tool_calls(&state.pool, &id).await?;
    let plans = repos::list_plans(&state.pool, &id).await?;
    let skeleton = q.skeleton.unwrap_or(false);
    let include_events = q.events.unwrap_or(true);
    // 坑位 J55：历史回放靠 events（thinking/verify/tool.result/cost 都持久化在这里），
    let (events, events_has_earlier) = if !include_events {
        (Vec::new(), false)
    } else {
        let raw = repos::list_events_tail(&state.pool, &id, EVENTS_PAGE).await?;
        let has_earlier = match raw.first() {
            Some(first) => !repos::list_events_before(&state.pool, &id, first.id, 1)
                .await?
                .is_empty(),
            None => false,
        };
        (events_to_json(raw, skeleton), has_earlier)
    };

    Ok(Json(json!({
        "session": session,
        "messages": messages,
        "tool_calls": tool_calls,
        "plans": plans,
        "events": events,
        "events_has_earlier": events_has_earlier,
    })))
}

/// GET /api/sessions/{id}/thinking?from=&to= — 思考全文懒加载（骨架回放的配套端点）。
#[derive(Debug, Deserialize)]
pub struct ThinkingQuery {
    pub from: i64,
    pub to: i64,
}

pub async fn thinking(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ThinkingQuery>,
) -> AppResult<Json<Value>> {
    // 会话存在性校验（与 events 端点同口径：不存在的会话直接 404）
    repos::get_session(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("会话 {id} 不存在")))?;
    let rows = repos::list_reasoning_between(&state.pool, &id, q.from, q.to).await?;
    // 区间内全部聚合后按序拼接（正常情况一轮思考聚合为一条；碎片被 thinking 隔开等
    let text = sample_reasoning_events(rows)
        .iter()
        .filter_map(|e| {
            serde_json::from_str::<serde_json::Value>(&e.payload_json)
                .ok()
                .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(str::to_string))
        })
        .collect::<String>();
    Ok(Json(json!({"text": text, "len": text.chars().count()})))
}

/// GET /api/sessions/{id}/events/before?before=&limit= — 面板"加载更早"（往前分页）。
#[derive(Debug, Deserialize)]
pub struct EventsQuery {
    #[serde(default)]
    pub before: i64,
    pub limit: Option<i64>,
}

pub async fn events_before(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<EventsQuery>,
) -> AppResult<Json<Value>> {
    repos::get_session(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("会话 {id} 不存在")))?;
    let limit = q.limit.unwrap_or(EVENTS_PAGE).clamp(1, EVENTS_PAGE);
    let rows = if q.before > 0 {
        repos::list_events_before(&state.pool, &id, q.before, limit).await?
    } else {
        repos::list_events_tail(&state.pool, &id, limit).await?
    };
    let has_earlier = match rows.first() {
        Some(first) => !repos::list_events_before(&state.pool, &id, first.id, 1)
            .await?
            .is_empty(),
        None => false,
    };
    // 与详情接口走同一个转换函数；这里一律给思考全文——翻历史的人正是在找细节。
    Ok(Json(json!({
        "events": events_to_json(rows, false),
        "has_earlier": has_earlier,
    })))
}

pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let _ = state.cancel_session(&id).await;
    let deleted = repos::delete_session(&state.pool, &id).await?;
    if deleted {
        crate::agent::memory::journal::purge_task_workspace(&state.pool, &id).await;
    }
    state.hub.remove(&id);
    state.forget_run(&id);
    // 审计 A3：删除会话时级联清理该 session 的记忆 + 工作区
    let _ = repos::forget_memory_by_session(&state.pool, &id).await;
    crate::agent::workspace::clear_session(&id);
    // 级联清理写授权记忆（确认门批准过的目录随会话作废）
    crate::path::clear_write_grants(&id);
    if !deleted {
        return Err(AppError::NotFound(format!("会话 {id} 不存在")));
    }
    Ok(Json(json!({"deleted": true, "id": id})))
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod sessions_tests;

/// GET /api/sessions/{id}/todos —— 本次任务的待办清单（结果区「待办」页用）。
pub async fn todos_get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let items = crate::agent::todo::list(&state.pool, &id).await;
    Ok(Json(json!({
        "items": items,
        "summary": crate::agent::todo::summary_line(&items),
    })))
}

/// PUT /api/sessions/{id}/todos —— 用户在面板上勾选/修改（整表替换）。
pub async fn todos_put(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(items): Json<Vec<crate::agent::todo::TodoItem>>,
) -> AppResult<Json<Value>> {
    crate::agent::todo::set(&state.pool, &id, items).await?;
    let now = crate::agent::todo::list(&state.pool, &id).await;
    Ok(Json(json!({
        "ok": true,
        "items": now,
        "summary": crate::agent::todo::summary_line(&now),
    })))
}
