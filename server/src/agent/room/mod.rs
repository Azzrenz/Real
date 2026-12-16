//! 房间（协作层 P2）：一个会话里多个 Agent 依次接活。
//!
//! 三条边界，写在这里免得后人越界：
//!
//! 1. **房间不是新引擎。** 每次发言就是一次现成的 `run_agent`，只是带上不同的身份前缀。
//!    收敛循环、止损、工具面、账本全部原样复用 —— 协作出问题不该去怀疑主循环。
//! 2. **发言权由后端算**（`speaker.rs` 的纯函数），模型只负责说。
//! 3. **一次用户消息 = 一条消息里的一局。** 预算按参与者数算，用光就收口，
//!    不留"再补一句"的口子；另外还有一条按天的房间预算，防的是整晚挂机。

pub mod speaker;

use crate::db::repos;
use crate::error::AppResult;
use crate::state::{AppState, CancelGuard, RunHandle};
use crate::agent::orchestration::workflow::AgentOutcome;
use serde_json::{json, Value};

use speaker::{budget_for, mention_in, next_speaker, Participant};

/// 一条消息里最多几个字留着给"续一棒"的提示（防止继续指令本身把上下文顶爆）
const CONTINUE_CAP: usize = 240;

/// 这个会话是不是房间（kind='room' 且至少两个人）。
/// 判据用"人数"而不是只用 kind：有人被踢出去之后，kind 可能还没来得及改。
pub async fn is_room(pool: &sqlx::SqlitePool, session_id: &str) -> bool {
    let kind: Option<String> = sqlx::query_scalar("SELECT kind FROM sessions WHERE id = ?1")
        .bind(session_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    if kind.as_deref() != Some("room") {
        return false;
    }
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_agents WHERE session_id = ?1")
        .bind(session_id)
        .fetch_one(pool)
        .await
        .unwrap_or(0);
    n > 1
}

/// 那一天已经烧掉多少（房间预算的取数口）
async fn today_spent(ctx: &AppState) -> f64 {
    repos::room_cost_since(&ctx.pool, &crate::agent::usage::day_start_utc(0))
        .await
        .unwrap_or(0.0)
}

fn daily_limit() -> f64 {
    std::env::var("REAL_ROOM_DAILY_YUAN")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| *v > 0.0)
        .unwrap_or(5.0)
}

/// 续一棒的提示。**要短、要指名、要交代上一棒**：
/// 只说"继续"会让下一位从零开始重读一遍上下文；说得太长又会把上一棒的原话复述一遍。
fn continue_prompt(prev: &str, next: &str) -> String {
    let mut p = format!(
        "【房间】{prev} 已经交了它那一棒（看上面的回答）。现在轮到你（{next}）：接着往下做，\
        不要复述它说过的话。做完了用一句结论收口；要交给别人，就在结论里 @ 它的名字。"
    );
    if p.chars().count() > CONTINUE_CAP {
        p = p.chars().take(CONTINUE_CAP).collect();
    }
    p
}

/// 一个房间的一局：谁先说、谁接、什么时候停。
pub async fn run_room(
    ctx: &AppState,
    session_id: &str,
    user_input: &str,
    image_blocks: Vec<Value>,
    run: RunHandle,
) -> AppResult<AgentOutcome> {
    let rows = repos::room_participants(&ctx.pool, session_id).await?;
    let parts: Vec<Participant> = rows
        .into_iter()
        .filter(|(_, name)| !name.trim().is_empty())
        .map(|(id, name)| Participant { id, name })
        .collect();

    // 一个人也算房间（可能是刚建、或别人被删了）：按单人跑，但记成 solo 发言
    if parts.len() <= 1 {
        let one = parts.first();
        let out = crate::agent::orchestration::run_agent(
            ctx,
            session_id,
            user_input,
            image_blocks,
            run.clone(),
            one.map(|p| p.id.as_str()),
            false,
        )
        .await?;
        if let Some(p) = one {
            let _ = repos::record_room_turn(&ctx.pool, session_id, &p.id, 0, "solo", 0.0).await;
        }
        return Ok(out);
    }

    // run 槽位由本函数独占（多轮共用同一个取消令牌），所以每轮都不再各自守槽
    let _guard = CancelGuard::new(ctx, session_id, &run.run_id);

    let budget = budget_for(parts.len());
    let limit = daily_limit();
    let mut spent_today = today_spent(ctx).await;
    if spent_today >= limit {
        tracing::warn!(session = session_id, spent_today, limit, "房间日预算已用尽：降级为单人");
        let host = &parts[0];
        return crate::agent::orchestration::run_agent(
            ctx,
            session_id,
            user_input,
            image_blocks,
            run,
            Some(host.id.as_str()),
            false,
        )
        .await;
    }

    let mut last: Option<String> = None;
    let mut assigned: Option<String> = None;
    let mut used: u32 = 0;
    let mut answer = String::new();
    let mut images = image_blocks;
    let mut stop_reason = "预算用尽";

    while used < budget {
        if run.cancel.is_cancelled() {
            stop_reason = "用户取消";
            break;
        }
        let mention = if used == 0 { mention_in(user_input, &parts) } else { None };
        let Some(sp) = next_speaker(&parts, last.as_deref(), mention.as_deref(), assigned.as_deref(), used, budget)
        else {
            stop_reason = "无可发言者";
            break;
        };

        // 日预算：每条消息之前已经查过一次，这里只防"这一局本身烧穿"
        if spent_today >= limit {
            stop_reason = "日预算用尽";
            break;
        }

        // 先广播"谁要说话"，再跑 —— 前端据此给接下来的回答贴发言人。
        // 顺序不能反：跑完再广播，流式回答已经在屏幕上，标签只能事后补，会跳一下。
        let _ = crate::sse::emit(
            ctx,
            session_id,
            "room.turn",
            json!({
                "agent_id": sp.id,
                "name": sp.name,
                "round": used,
                "reason": sp.reason.as_str(),
            }),
        )
        .await;

        let input = if used == 0 {
            user_input.to_string()
        } else {
            continue_prompt(last.as_deref().unwrap_or("上一位"), &sp.name)
        };

        let out = match crate::agent::orchestration::run_agent(
            ctx,
            session_id,
            &input,
            std::mem::take(&mut images),
            run.clone(),
            Some(sp.id.as_str()),
            false,
        )
        .await
        {
            Ok(o) => o,
            Err(e) => {
                // 中途失败不连坐：已经说过的留在历史里，把错抛给上层记日志
                tracing::warn!(session = session_id, agent = %sp.id, error = %e, "房间发言失败");
                if answer.is_empty() {
                    return Err(e);
                }
                stop_reason = "发言失败";
                break;
            }
        };

        let cost = repos::last_turn_cost(&ctx.pool, session_id).await.unwrap_or(0.0);
        spent_today += cost;
        let _ = repos::record_room_turn(
            &ctx.pool,
            session_id,
            &sp.id,
            used as i64,
            sp.reason.as_str(),
            cost,
        )
        .await;

        assigned = mention_in(&out.answer, &parts).filter(|id| Some(id) != Some(&sp.id));
        answer = out.answer;
        last = Some(sp.id);
        used += 1;
    }

    let _ = crate::sse::emit(
        ctx,
        session_id,
        "room.stop",
        json!({
            "rounds": used,
            "budget": budget,
            "why": stop_reason,
            "spent_today": spent_today,
            "daily_limit": limit,
        }),
    )
    .await;

    Ok(AgentOutcome { answer })
}

#[cfg(test)]
mod room_tests {
    use super::*;

    #[test]
    fn continue_prompt_names_both_sides_and_forbids_parroting() {
        let p = continue_prompt("阿罗", "贝斯");
        assert!(p.contains("阿罗"), "必须交代上一棒是谁");
        assert!(p.contains("贝斯"), "必须点名轮到谁");
        assert!(p.contains("不要复述"), "不复述这条要写死，否则历史会翻倍");
        assert!(p.chars().count() <= CONTINUE_CAP);
    }

    #[test]
    fn continue_prompt_is_capped() {
        let long = "名".repeat(400);
        assert!(continue_prompt(&long, &long).chars().count() <= CONTINUE_CAP);
    }

    #[test]
    fn daily_limit_has_a_sane_default() {
        // 不设环境变量时是 5 元：够一次像样的协作，又不至于一夜之间烧掉一个月
        assert!(daily_limit() > 0.0);
    }
}
