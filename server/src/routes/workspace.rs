//! 工作台层（P1）：一个聚合视图 + 看板拖拽。
//!
//! 为什么是**一个**聚合接口而不是四个：前端进工作台要的是"一眼看全"，
//! 四个请求会各自到达、各自闪烁。这里一次查完、一次返回。
//!
//! 边界：本模块只读（除看板那一处写）。所有数字都来自既有账本（`turn_logs`）与
//! 会话表，不在这里重算任何东西 —— 算账是 `cost.rs` 的事，这里只切片。

use crate::db::repos;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use crate::agent::usage::{day_start_utc, week_start_utc};
use chrono::{DateTime, Local};
use serde::Deserialize;
use serde_json::{json, Value};

/// 运行历史一次给多少条（够扫一眼最近在干什么，又不至于把面板拉成一条长河）
const HISTORY_LIMIT: i64 = 20;

pub async fn overview(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let sessions = repos::list_sessions(&state.pool).await?;

    // ── 看板：五栏，空栏也要出现（否则界面会"少一格"，像是加载失败）──
    let mut board = serde_json::Map::new();
    for b in repos::BOARDS {
        board.insert(b.to_string(), json!([]));
    }
    // ── 今日：今天动过的任务 + 有几个在跑 / 卡住 ──
    let now_local = Local::now();
    let mut today_count = 0;
    let mut running = 0;
    let mut blocked = 0;
    for s in &sessions {
        if let Ok(dt) = DateTime::parse_from_rfc3339(&s.updated_at) {
            if dt.with_timezone(&Local).date_naive() == now_local.date_naive() {
                today_count += 1;
            }
        }
        if matches!(
            s.status.as_str(),
            "planning" | "executing" | "solving" | "reflecting" | "replanning"
        ) {
            running += 1;
        }
        if s.board == "blocked" {
            blocked += 1;
        }
        let row = json!({
            "id": s.id,
            "title": s.title,
            "area": s.area,
            "status": s.status,
            "agent_id": s.agent_id,
            "model": s.model,
            "updated_at": s.updated_at,
        });
        let slot = board
            .entry(s.board.clone())
            .or_insert_with(|| json!([]));
        if let Some(arr) = slot.as_array_mut() {
            arr.push(row);
        }
    }
    let next_job = repos::next_scheduled(&state.pool).await?;

    // ── 账本：今天 / 本周 / 按 Agent ──
    let today = repos::ledger_since(&state.pool, &day_start_utc(0)).await?;
    let week = repos::ledger_since(&state.pool, &week_start_utc()).await?;
    let by_agent = repos::ledger_by_agent(&state.pool, &week_start_utc()).await?;

    // ── 运行历史 ──
    let history = repos::recent_turns(&state.pool, HISTORY_LIMIT).await?;

    // ── 养成：等着点头的候选 + 最近长出来的东西（P4）──
    // 这里只读：采纳动作在 growth 模块，走"人点一下"的路。
    let pending = crate::agent::evolution::pending(&state.pool, 20).await?;
    let adopted = crate::agent::evolution::recently_adopted(&state.pool, 5).await?;

    Ok(Json(json!({
        "today": {
            "tasks_touched": today_count,
            "running": running,
            "blocked": blocked,
            "open": sessions.iter().filter(|s| s.board != "done" && s.board != "archive").count(),
            "next_scheduled": next_job.map(|(name, at)| json!({"name": name, "at": at})),
        },
        "board": board,
        "ledger": {
            "today": today,
            "week": week,
            "by_agent": by_agent.into_iter()
                .map(|(id, cost, calls)| json!({"agent_id": id, "cost_yuan": cost, "turns": calls}))
                .collect::<Vec<_>>(),
        },
        "history": history,
        "growth": {
            "pending": pending,
            "recent_adopted": adopted,
        },
    })))
}

#[derive(Debug, Deserialize)]
pub struct BoardReq {
    pub board: String,
}

/// 拖一栏：只改 `board`，**不动 `updated_at`** ——
/// 拖动是人的整理动作，不是任务有进展；改了 updated_at 会让任务列表的排序整片跳动。
pub async fn set_board(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<BoardReq>,
) -> AppResult<Json<Value>> {
    let board = req.board.trim();
    if !repos::BOARDS.contains(&board) {
        return Err(AppError::Validation(format!(
            "未知栏位 `{board}`：只能是 {}",
            repos::BOARDS.join(" / ")
        )));
    }
    if repos::get_session(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("会话 {id} 不存在")));
    }
    repos::set_session_board(&state.pool, &id, board).await?;
    Ok(Json(json!({"ok": true, "board": board})))
}

#[cfg(test)]
#[path = "workspace_tests.rs"]
mod workspace_tests;
