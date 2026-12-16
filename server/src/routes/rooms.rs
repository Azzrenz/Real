//! 房间成员接口（协作层 P2）。
//!
//! 一条会话 = 一个房间。solo 房只有一行参与者，room 房有多行。
//! 本层只负责"谁在房里"，谁先说话由 `agent/room/speaker.rs` 算 —— 两件事分开，
//! 是因为"成员"会被人改，"发言权"必须可复算。

use crate::db::repos;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

/// 房间上限。不是拍脑袋：每个参与者一份前缀（含约 7.5k token 的工具面，见 ADR 0001 结论三），
/// 5 个人的房间，一条消息的固定成本就是单人的五倍。要开更多得先改装配，别只改这个数。
const MAX_PARTICIPANTS: usize = 5;

pub async fn list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let rows = repos::room_participants(&state.pool, &id).await?;
    let mut items = Vec::with_capacity(rows.len());
    for (agent_id, name) in rows {
        let a = repos::get_agent(&state.pool, &agent_id).await?;
        items.push(json!({
            "agent_id": agent_id,
            "name": if name.trim().is_empty() { agent_id.clone() } else { name },
            "role": a.as_ref().map(|x| x.role.clone()).unwrap_or_default(),
            "avatar": a.as_ref().map(|x| x.avatar.clone()).unwrap_or_default(),
            "enabled": a.as_ref().map(|x| x.enabled != 0).unwrap_or(true),
        }));
    }
    // kind 直接读列，不进 SessionRow：它只有"装配路径"这一个用途，
    // 塞进会话契约会让前端多一个不需要理解的字段。
    let kind: String = sqlx::query_scalar("SELECT kind FROM sessions WHERE id = ?1")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?
        .unwrap_or_else(|| "solo".to_string());
    Ok(Json(json!({"participants": items, "kind": kind})))
}

#[derive(Debug, Deserialize)]
pub struct AddParticipantReq {
    pub agent_id: String,
}

pub async fn add(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AddParticipantReq>,
) -> AppResult<Json<Value>> {
    let aid = req.agent_id.trim();
    if aid.is_empty() {
        return Err(AppError::Validation("agent_id 不能为空".into()));
    }
    if repos::get_session(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("会话 {id} 不存在")));
    }
    let agent = repos::get_agent(&state.pool, aid)
        .await?
        .ok_or_else(|| AppError::Validation(format!("Agent `{aid}` 不存在")))?;
    if agent.enabled == 0 {
        return Err(AppError::Validation(format!("Agent `{aid}` 已停用")));
    }
    let current = repos::room_participants(&state.pool, &id).await?;
    if current.len() >= MAX_PARTICIPANTS && !current.iter().any(|(x, _)| x == aid) {
        return Err(AppError::Validation(format!(
            "一个房间最多 {MAX_PARTICIPANTS} 个人：每多一个人就多一份工具面前缀，成本是线性的"
        )));
    }
    repos::add_room_participant(&state.pool, &id, aid).await?;
    let _ = repos::touch_agent_active(&state.pool, aid).await;
    tracing::info!(session = %id, agent = %aid, "Agent 已加入房间");
    let n = repos::room_participants(&state.pool, &id).await?.len();
    Ok(Json(json!({"ok": true, "participants": n, "kind": if n > 1 { "room" } else { "solo" } })))
}

pub async fn remove(
    State(state): State<AppState>,
    Path((id, agent_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    if repos::get_session(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("会话 {id} 不存在")));
    }
    repos::remove_room_participant(&state.pool, &id, &agent_id).await?;
    let n = repos::room_participants(&state.pool, &id).await?.len();
    tracing::info!(session = %id, agent = %agent_id, left = n, "Agent 已离开房间");
    Ok(Json(json!({"ok": true, "participants": n, "kind": if n > 1 { "room" } else { "solo" } })))
}
