//! 经验树管理（结果区「项目」页用）：全局经验库，非会话级。
use crate::agent::experience;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::{extract::State, Json};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
pub struct Action {
    pub action: String,
    #[serde(default)] pub text: String,
    #[serde(default)] pub triggers: Vec<String>,
    #[serde(default)] pub source: String,
    #[serde(default)] pub parent: Option<String>,
    #[serde(default)] pub id: String,
    #[serde(default)] pub auto: bool,
    /// pin/unpin 用：是否设成常驻（每轮直接注入，不等触发词）。
    #[serde(default)] pub pinned: Option<bool>,
}

pub async fn get(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(json!({
        "items": experience::list(&state.pool).await,
        "candidates": experience::candidates(&state.pool).await,
    })))
}

pub async fn put(State(state): State<AppState>, Json(a): Json<Action>) -> AppResult<Json<Value>> {
    let p = &state.pool;
    match a.action.as_str() {
        "add" => { experience::add(p, &a.text, a.triggers, &a.source, a.parent.as_deref()).await?; }
        "accept" => { experience::accept(p, &a.id).await?; }
        "reject" => { experience::reject(p, &a.id).await?; }
        "remove" => { experience::remove(p, &a.id).await?; }
        "useful" => { experience::feedback(p, &a.id, true).await?; }
        "useless" => { experience::feedback(p, &a.id, false).await?; }
        "propose" => { experience::propose(p, &a.text, a.triggers, &a.source, a.parent.as_deref(), a.auto).await?; }
        "pin" => {
            let on = a.pinned.unwrap_or(true);
            if !experience::set_pinned(p, &a.id, on).await? {
                return Err(AppError::Validation(format!("经验 {} 不存在", a.id)));
            }
        }
        other => return Err(AppError::Validation(format!("不支持的 action: {other}"))),
    }
    Ok(Json(json!({"ok": true})))
}
