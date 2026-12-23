//! 上下文重置续跑：长任务不在原地压摘要，而是新建会话（新上下文）带着状态文件继续。
//! 步骤：读旧会话最新摘要卡（goal/open/next）与用户最后一条指令 → 新建同工作区/模型/Agent 的会话
//! （标题加「（续跑）」）→ 写入交接消息（指向 `.real/cognition.md`、`longterm/memory.md`）→ 立即启动一轮。
//!
//! 经验（上下文 / 状态外置）：重置前先检查原会话无活跃 run，避免同工作区双写冲突；状态只认文件，新会话不重放旧史。
//! 经验（配置一致性）：新会话必须复制 workspace / model / agent 三个字段，缺一个会导致项目根或模型路由漂移。
//! 经验（可追溯）：旧会话保留不删，交接消息完整落库，可回放。
//! env：`REAL_RALPH=0/off/false` 关。

use crate::agent::orchestration::run_agent;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use serde_json::{json, Value};

pub fn enabled() -> bool {
    !matches!(
        std::env::var("REAL_RALPH").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

fn clip(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        t.to_string()
    } else {
        let mut o: String = t.chars().take(max).collect();
        o.push('…');
        o
    }
}

/// 生成交接文本（新会话第一条用户消息）：让新上下文从文件恢复状态，而不是重读旧史。
pub async fn build_handoff(state: &AppState, old_session_id: &str, ws: &str) -> String {
    let last_user: Option<String> = sqlx::query_scalar(
        "SELECT content FROM messages
          WHERE session_id = ?1 AND role = 'user'
            AND COALESCE(json_extract(item_json, '$.interjection'), 0) = 0
          ORDER BY rowid DESC LIMIT 1",
    )
    .bind(old_session_id)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    let digest = crate::db::repos::list_turn_digests(&state.pool, old_session_id)
        .await
        .ok()
        .and_then(|rows| rows.last().cloned())
        .and_then(|r| {
            serde_json::from_str::<crate::agent::memory::turn_digest::DigestCard>(&r.card_json).ok()
        });

    let mut out = String::from(
        "【续跑 · 新上下文交接（上一会话的对话历史已清空重置）】\n\
状态不在对话历史里，都在文件里——**先读状态文件确认现状再动手**，不要凭记忆猜：\n",
    );
    if ws.trim().is_empty() {
        out.push_str("- 工作区：未绑定（先确认当前工作目录/项目路径）\n");
    } else {
        let cog = std::path::Path::new(ws).join(".real").join("cognition.md");
        let lt = crate::agent::memory::facts::index_path(ws);
        let lt_dir = crate::agent::memory::journal::longterm_dir(ws);
        out.push_str(&format!(
            "- 项目状态/交接（进度、接下来、规矩与坑）：{}（{}；先 read）\n",
            cog.display(),
            if cog.exists() { "存在" } else { "还没有：可读 git/文件现状" }
        ));
        out.push_str(&format!(
            "- 长期知识：{}（索引；一条事实一个文件在 {}）\n",
            lt.display(),
            lt_dir.join("facts").display()
        ));
    }
    if let Some(c) = &digest {
        if !c.goal.is_empty() {
            out.push_str(&format!("- 上一阶段目标：{}\n", clip(&c.goal, 160)));
        }
        if !c.open.is_empty() {
            out.push_str(&format!("- 未决：{}\n", c.open.join("；")));
        }
        if !c.next.is_empty() {
            out.push_str(&format!("- 下一步：{}\n", clip(&c.next, 120)));
        }
    }
    if let Some(u) = last_user {
        let u = u.trim();
        if !u.is_empty() {
            out.push_str(&format!("- 用户最后一条指令（原话节选）：{}\n", clip(u, 360)));
        }
    }
    out.push_str(
        "要求：先 read 上述状态文件对齐现状；**跳过已完成且验证过的步骤**，直接接着未完成的部分干；\
做完同样要更新状态文件/日志。",
    );
    out
}

/// 执行一次上下文重置：新建会话 + 交接消息 + 启动一轮。返回 (new_session_id, run_id, seed)。
pub async fn reset(state: &AppState, old_session_id: &str) -> AppResult<(String, String, String)> {
    if !enabled() {
        return Err(AppError::Validation("续跑已关闭（REAL_RALPH=0）".into()));
    }
    let old = crate::db::repos::get_session(&state.pool, old_session_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("会话 {old_session_id} 不存在")))?;
    if state.has_active_run(old_session_id) {
        return Err(AppError::Validation(
            "原会话任务正在运行——先等结束或停止，再开新上下文续跑".into(),
        ));
    }
    let ws = crate::db::repos::get_session_workspace(&state.pool, old_session_id)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let seed = build_handoff(state, old_session_id, &ws).await;

    // 新会话：同工作区 / 模型 / Agent；标题加「（续跑）」
    let title = format!("{}（续跑）", clip(&old.title, 34));
    let new = crate::db::repos::create_session(&state.pool, &title, &old.system_prompt).await?;
    if let Some(m) = old.model.as_deref().filter(|m| !m.trim().is_empty()) {
        let _ = crate::db::repos::set_session_model(&state.pool, &new.id, Some(m)).await;
    }
    if !ws.trim().is_empty() {
        let _ = crate::db::repos::set_session_workspace(&state.pool, &new.id, ws.trim()).await;
    }
    if !old.agent_id.trim().is_empty() {
        let _ = crate::db::repos::set_session_agent(&state.pool, &new.id, old.agent_id.trim()).await;
    }

    // 交接消息落库（新会话第一条 user 消息：历史重建/摘要/前端气泡都用同一套）
    let item_json = json!({
        "type": "message",
        "role": "user",
        "content": [{"type": "input_text", "text": seed}],
    });
    crate::db::repos::insert_message(
        &state.pool,
        &new.id,
        "user",
        &seed,
        Some(&serde_json::to_string(&item_json).unwrap_or_default()),
    )
    .await?;

    // 启动一轮（与普通发送同一编排入口）
    let ctx = state.clone();
    let sid = new.id.clone();
    let run = state.open_run(&sid);
    let run_id = run.run_id.clone();
    let task_run = run.clone();
    let seed_for_run = seed.clone();
    tokio::spawn(async move {
        let cancel = task_run.cancel.clone();
        let result = run_agent(&ctx, &sid, &seed_for_run, Vec::new(), task_run, None, true).await;
        if let Err(e) = result {
            if cancel.is_cancelled() {
                let payload = json!({"message": "任务已被取消"});
                if let Ok(seq) = crate::db::repos::insert_event(&ctx.pool, &sid, crate::sse::EV_CANCELLED, &payload).await {
                    ctx.hub.publish(&sid, seq, crate::sse::EV_CANCELLED, payload);
                }
                return;
            }
            tracing::error!(session = %sid, error = %e, "续跑：编排运行失败");
            let _ = crate::db::repos::update_session_status(&ctx.pool, &sid, "error").await;
        }
    });

    tracing::info!(
        old_session = %old_session_id,
        new_session = %new.id,
        run = %run_id,
        workspace = %ws,
        "续跑：已新建上下文并启动"
    );
    Ok((new.id, run_id, seed))
}

/// 解析 JSON Value 辅助（接口回包用）。
pub fn resp_json(new_id: &str, run_id: &str, seed: &str) -> Value {
    json!({
        "ok": true,
        "session_id": new_id,
        "run_id": run_id,
        "seed": seed,
        "note": "新会话已创建并启动；请切换到该会话查看（旧会话保留原记录）。",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_clip_works() {
        assert_eq!(clip("  你好世界  ", 3), "你好世…");
        assert_eq!(clip("abc", 5), "abc");
    }
}
