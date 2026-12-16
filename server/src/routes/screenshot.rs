//! 用户快捷键截屏：不走模型，直接截全屏返回 data URL 给输入框当附件。

use crate::error::{AppError, AppResult};
use axum::Json;
use serde_json::Value;

pub async fn capture() -> AppResult<Json<Value>> {
    let v = tokio::task::spawn_blocking(crate::tools::computer::capture_screen_data_url)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
        .map_err(AppError::Validation)?;
    Ok(Json(v))
}
