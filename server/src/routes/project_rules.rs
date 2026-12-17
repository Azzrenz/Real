//! 项目总纲（属于本项目组的常驻流程/约定）读写接口。
//!
//! 与 cognition 同一条边界：**只按 session_id 取会话已绑定的工作区**，不收前端传来的任意路径，
//! 避免已配对设备把写入口当成任意文件写入。
//! 存在 `<工作区>/.real/PROJECT.md`，每轮在该项目里自动全文注入（见 workflow.rs）。

use crate::agent::memory::project_rules;
use crate::db::repos;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
pub struct RulesQuery {
    pub session_id: String,
}

#[derive(Debug, Deserialize)]
pub struct RulesPatch {
    pub session_id: String,
    #[serde(default)]
    pub text: String,
}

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
            "这个任务还没有工作区：先让它动一次项目（或指定目录），再来看项目总纲".into(),
        ));
    }
    Ok(norm)
}

fn view(ws: &str, text: String, exists: bool) -> Value {
    json!({
        "workspace": ws,
        "path": project_rules::path_of(ws).display().to_string(),
        "exists": exists,
        "text": text,
    })
}

/// GET /api/project-rules?session_id=…
pub async fn get(
    State(state): State<AppState>,
    Query(q): Query<RulesQuery>,
) -> AppResult<Json<Value>> {
    let ws = workspace_of(&state, &q.session_id).await?;
    let exists = project_rules::exists(&ws);
    let text = project_rules::read(&ws).unwrap_or_default();
    Ok(Json(view(&ws, text, exists)))
}

/// PUT /api/project-rules —— 保存整份总纲（人工整理/删减都走这里）。
pub async fn put(
    State(state): State<AppState>,
    Json(p): Json<RulesPatch>,
) -> AppResult<Json<Value>> {
    let ws = workspace_of(&state, &p.session_id).await?;
    project_rules::write(&ws, &p.text).map_err(AppError::Validation)?;
    let text = project_rules::read(&ws).unwrap_or_default();
    Ok(Json(view(&ws, text, true)))
}
