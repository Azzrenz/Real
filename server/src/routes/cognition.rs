//! 项目进度卡（交接班）的读写接口 —— 结果区「项目」页与设置面共用。
//!
//! 为什么按 **session_id** 取工作区、而不是让前端传路径：
//! 写接口一旦接受任意路径，就等于把"改任意目录下的文件"暴露给已配对的设备。
//! 这里的路径只能来自服务端自己记的会话工作区，前端无法指定。

use crate::agent::memory::cognition;
use crate::db::repos;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
pub struct CogQuery {
    pub session_id: String,
}

#[derive(Debug, Deserialize)]
pub struct CogPatch {
    pub session_id: String,
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub next: Option<Vec<String>>,
    #[serde(default)]
    pub rules: Option<Vec<String>>,
    #[serde(default)]
    pub done: Option<Vec<String>>,
    #[serde(default)]
    pub traps: Option<Vec<String>>,
}

/// 会话工作区。没有工作区的会话直接说明白 —— 别让它写到一个猜出来的目录里。
async fn workspace_of(state: &AppState, session_id: &str) -> AppResult<String> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return Err(AppError::Validation("缺少 session_id".into()));
    }
    let ws = repos::get_session_workspace(&state.pool, sid)
        .await?
        .unwrap_or_default();
    let norm = crate::path::normalize_workspace(&ws);
    if norm.is_empty() {
        return Err(AppError::Validation(
            "这个任务还没有工作区：先让它动一次项目（或指定目录），再来看项目进度".into(),
        ));
    }
    Ok(norm)
}

/// GET /api/cognition?session_id=…
pub async fn get(
    State(state): State<AppState>,
    Query(q): Query<CogQuery>,
) -> AppResult<Json<Value>> {
    let ws = workspace_of(&state, &q.session_id).await?;
    // 第一次打开就该有骨架：这是"功能"，不是"等它跑完一轮才出现的东西"。
    cognition::ensure(&ws)?;
    let v = cognition::view(&ws);
    Ok(Json(json!({
        "workspace": ws,
        "path": v.path,
        "exists": v.exists,
        "stage": v.stage,
        "recent": v.recent,
        "next": v.next,
        "rules": v.rules,
        // 引用的文件改过的条目：面板据此标"可能过期"，不是改原文。
        "stale": cognition::staleness(&ws),
    })))
}

/// PUT /api/cognition —— 只写语义三段；「最近做完」由收尾钩子维护，这里拒收。
pub async fn put(
    State(state): State<AppState>,
    Json(req): Json<CogPatch>,
) -> AppResult<Json<Value>> {
    let ws = workspace_of(&state, &req.session_id).await?;
    if req.stage.is_none() && req.next.is_none() && req.rules.is_none() && req.done.is_none() && req.traps.is_none() {
        return Err(AppError::Validation("没有要更新的字段".into()));
    }
    if let Some(s) = &req.stage {
        if s.chars().count() > 200 {
            return Err(AppError::Validation("「现在到哪一步」最多 200 字".into()));
        }
    }
    cognition::update_all(
        &ws,
        req.stage.as_deref(),
        req.next.as_deref(),
        req.rules.as_deref(),
        req.done.as_deref(),
        req.traps.as_deref(),
    )?;
    let v = cognition::view(&ws);
    Ok(Json(json!({
        "ok": true,
        "path": v.path,
        "stage": v.stage,
        "recent": v.recent,
        "next": v.next,
        "rules": v.rules,
        "done": v.done,
        "traps": v.traps,
        "stale": cognition::staleness(&ws),
    })))
}

/// POST /api/cognition/rebase —— “这些条目我确认过了”：重取指纹，清掉过期标记。
/// 注意它只动基线，不改任何条目文本。
pub async fn rebase(
    State(state): State<AppState>,
    Json(req): Json<CogQuery>,
) -> AppResult<Json<Value>> {
    let ws = workspace_of(&state, &req.session_id).await?;
    cognition::refresh_baseline(&ws, true)?;
    let v = cognition::view(&ws);
    Ok(Json(json!({
        "ok": true,
        "stage": v.stage,
        "recent": v.recent,
        "next": v.next,
        "rules": v.rules,
        "stale": cognition::staleness(&ws),
    })))
}
