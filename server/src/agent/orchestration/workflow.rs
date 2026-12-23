//! 基座：消息进 → 答案出（三相自旋工作流）


use crate::error::{is_transport_error, is_upstream_unavailable, AppError, AppResult};
use crate::model::types::{
    to_wire_items, FunctionCall, InputItem, ResponsesRequest, StreamResult, ToolChoice,
};
use crate::mcp::envelope::ToolEnvelope;
use crate::state::AppState;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

// ── 子域归位 ────────────────────────────────────────────────────────────
// 原先散落在本文件的补丁函数族，已按职责迁至兄弟模块：
//   inject.rs —— 注入物裁剪（cap_inject / inject_weight / cap_inject_weighted / env_cap）
//   stall.rs  —— 无进展止损判据（edit_signature / empty_spin_signal / stall_reason_of）
//   text.rs   —— 文本骨架工具（is_skeleton_line / extract_skeleton / clip_utf8）
// 此处只导入**本文件真正调用**的项；测试所需的其余项由 `workflow_tests.rs` 自行从子域导入。
use super::inject::{cap_inject, cap_inject_weighted, env_cap};
use super::stall::{edit_signature, empty_spin_signal, idle_explore_hint, stall_reason_of};
use super::text::{clip_utf8, extract_skeleton};
use super::contract::contract_for;
use super::tooling::{tool_envelope_secs, verify_auto_enabled, TOOL_TIMEOUT_DEFAULT};

// ── 调参集中地（全部有默认值，环境变量见注释）──
const MIRROR_MIN_INTERVAL: u32 = 10;
/// 运行结果（对外只暴露答案；事实走事件流）
pub struct AgentOutcome {
    pub answer: String,
}

// 入口：工作平台唯一的 agent 启动点（chat 路由 / 定时任务共用）

/// `as_agent`：以谁的身份跑（房间用）。`None` = 用会话绑定的那个。
/// `owns_run`：本次调用是否顺手守住 run 槽位。房间一次消息跑多轮、共用同一个令牌，
/// 槽位必须由驱动层独占——每轮各守一次，第一轮结束就把槽清掉，后面几轮取消不动。
pub async fn run_agent(
    ctx: &AppState,
    session_id: &str,
    user_input: &str,
    image_blocks: Vec<Value>,
    run: crate::state::RunHandle,
    as_agent: Option<&str>,
    owns_run: bool,
) -> AppResult<AgentOutcome> {
    let run_id = run.run_id.clone();
    let user_input = crate::routes::chat::sanitize_user_input(user_input).trim().to_string();

    // ── 事件封顶：会话事件超水位删最旧（REAL_EVENTS_CAP，默认 15 万）──
    match std::env::var("REAL_EVENTS_CAP")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(150_000)
    {
        cap if cap > 0 => {
            match crate::db::repos::trim_events_to_cap(&ctx.pool, session_id, cap).await {
                Ok(n) if n > 0 => {
                    tracing::info!(session = session_id, trimmed = n, cap, "events 超水位已裁剪");
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(session = session_id, error = %e, "events 裁剪失败（不影响主流程）"),
            }
        }
        _ => {}
    }

    // ── 技能调用："/技能名 参数" → SKILL.md 全文挂载为本轮执行框架 ──
    let user_input = if let Some(rest) = user_input.strip_prefix('/') {
        let rest = rest.trim_start();
        let (nm, args) = match rest.find(char::is_whitespace) {
            Some(i) => (&rest[..i], rest[i..].trim()),
            None => (rest, ""),
        };
        // 停用的技能不注入：启停必须真的有作用，否则「关掉」只是个装饰。
        // 名单读不到时按「不可用」处理：少用一个技能是小事，违背用户关掉的开关不是。
        let usable = match crate::routes::skills::disabled_names(&ctx.pool).await {
            Ok(off) => !off.contains(&crate::routes::skills::sanitize_skill_name(nm)),
            Err(e) => {
                tracing::error!(error = %e, skill = nm, "停用名单读取失败：本轮不注入该技能");
                false
            }
        };
        if !usable {
            tracing::info!(skill = nm, "技能已停用，本轮不注入正文");
        }
        match crate::routes::skills::load_skill_text(nm) {
            Some(skill) if usable => {
                // 围栏：技能正文是外部文本，不能与系统纪律平铺（见 context::fence_skill）
                let fenced = crate::agent::context::fence_skill(nm, &skill);
                if args.is_empty() {
                    format!("{fenced}

【本轮任务】按以上技能工作流执行。")
                } else {
                    format!("{fenced}

【本轮任务】按以上技能工作流执行，任务参数：{args}")
                }
            }
            _ => user_input,
        }
    } else {
        user_input
    };

    // 记忆写入三连（主题/偏好/凭证）——写入失败不影响主流程
    let _ = crate::agent::memory::theme::store_theme(&ctx.pool, session_id, &user_input, None).await;
    let _ = crate::agent::memory::theme::store_preferences(&ctx.pool, session_id, &user_input).await;
    let _ = crate::agent::memory::theme::store_credentials(&ctx.pool, session_id, &user_input).await;

    // run 的身份与取消令牌由路由层创建（routes/chat.rs open_run）——
    let cancel = run.cancel.clone();
    let _guard = owns_run.then(|| crate::state::CancelGuard::new(ctx, session_id, &run_id));

    let (model, effort) = {
        let model = ctx.effective_model(session_id).await;
        let s = ctx.settings.read().await;
        // 档位决策的**唯一实现** = `config::settings::resolve_effort_for`（按模型覆盖优先，其次全局自适应）。
        let effort = crate::config::settings::resolve_effort_for(
            &model,
            &s.thinking_mode,
            &s.thinking_effort,
            &user_input,
            &s.model_efforts,
        );
        (model, effort)
    };
    let cost = Arc::new(std::sync::Mutex::new(crate::cost::CostTracker::with_model(&model)));
    let billing_model = model.clone();

    crate::db::repos::update_session_status(&ctx.pool, session_id, "planning").await?;

    // 历史（多轮会话）与记忆上下文（插槽附件：没有也能跑）
    let history_build = crate::agent::history::build_history(&ctx.pool, session_id).await?;
    let (history, history_last_user_id) = (history_build.items, history_build.last_user_id);
    let ws_before = crate::db::repos::get_session_workspace(&ctx.pool, session_id)
        .await
        .ok()
        .flatten();
    let memory_ctx = crate::agent::memory::build_memory_prompt(&ctx.pool, session_id, &user_input)
        .await?
        .unwrap_or_default();
    // 轮任务关键词激活：命中任务要点自动回灌（后端行为）
    let turn_hints = crate::agent::memory::turn_log::activate(&ctx.pool, session_id, &user_input)
        .await
        .unwrap_or_default();
    let target_anchor = {
        let ws = crate::db::repos::get_session_workspace(&ctx.pool, session_id)
            .await
            .ok()
            .flatten();
        // 口语项目名命中名录（"查 Real 的问题"这类不带盘符的说法，路径抽取抽不到）
        let named = crate::agent::memory::project_registry::lookup(&ctx.pool, &user_input).await;
        let named_ref = named.as_ref().map(|(p, a)| (p.as_str(), a.as_str()));
        crate::agent::memory::project_profile::target_anchor_full(
            &user_input,
            crate::agent::memory::project_profile::AnchorInput {
                workspace: ws.as_deref(),
                named: named_ref,
                prev: ws_before.as_deref(),
            },
        )
        .unwrap_or_default()
    };
    let path_facts = {
        let args_list = crate::db::repos::recent_tool_args(&ctx.pool, session_id, 12)
            .await
            .unwrap_or_default();
        let mut paths: Vec<String> = Vec::new();
        for a in args_list {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&a) {
                paths.extend(crate::path::structured_paths_from_args(&v));
            }
        }
        crate::path::live_paths_block(&paths, 8)
    };
    let struct_tree = {
        let known = crate::agent::workspace::known_files(session_id);
        crate::agent::memory::project_profile::tree_view(&known).unwrap_or_default()
    };
    let mut memory_ctx = if turn_hints.is_empty() {
        cap_inject_weighted(memory_ctx, env_cap("REAL_MEMORY_CTX_CAP", crate::agent::history::th::INJECT_MEMORY_CHARS), "记忆上下文")
    } else if memory_ctx.is_empty() {
        cap_inject(turn_hints, env_cap("REAL_TURN_HINTS_CAP", crate::agent::history::th::INJECT_TURN_HINTS_CHARS), "轮任务回灌")
    } else {
        let m = cap_inject_weighted(memory_ctx, env_cap("REAL_MEMORY_CTX_CAP", crate::agent::history::th::INJECT_MEMORY_CHARS), "记忆上下文");
        let t = cap_inject(turn_hints, env_cap("REAL_TURN_HINTS_CAP", crate::agent::history::th::INJECT_TURN_HINTS_CHARS), "轮任务回灌");
        format!("{m}\n\n{t}")
    };
    // 项目总纲（属于本项目组的常驻流程/约定）+ 常驻经验：**零调用**，每轮直接注入，
    // 不等触发词、不需要模型去 read/调技能。放在记忆裁剪之后（不吃 6000 字记忆配额）并置顶。
    {
        let ws_rules = crate::db::repos::get_session_workspace(&ctx.pool, session_id)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut always = crate::agent::memory::project_rules::render_for_prompt(
            &ws_rules,
            crate::agent::memory::project_rules::INJECT_CHARS,
        );
        // 项目根已有 AGENTS.md 也接进来：小手册全文，大手册（如 Clef 25KB）只给目录索引按需 read。
        always.push_str(&crate::agent::memory::project_rules::render_agents_index(&ws_rules, 0));
        let pinned = crate::agent::experience::pinned_for(&ctx.pool, 12).await;
        always.push_str(&crate::agent::experience::render_pinned(&pinned));
        if !always.is_empty() {
            memory_ctx = if memory_ctx.is_empty() {
                always
            } else {
                format!("{always}\n{memory_ctx}")
            };
        }
    }
    // 技能薄索引（0028）：只注入 name+description（目录扫描，薄）；用户以 /技能名 调用全文
    if let Ok(rd) = std::fs::read_dir(crate::routes::skills::skills_root()) {
        // 停用的技能不该出现在「可用技能」里 —— 那等于告诉模型它可用。
        // 名单读不到就整块不注入：宁可这轮少一个索引，也不能把用户关掉的技能说成可用。
        let off = match crate::routes::skills::disabled_names(&ctx.pool).await {
            Ok(o) => Some(o),
            Err(e) => {
                tracing::error!(error = %e, "停用名单读取失败：本轮不注入技能索引");
                None
            }
        };
        if let Some(off) = off {
            let skills_root = crate::routes::skills::skills_root();
            let mut idx = format!(
                "【可用技能】根目录：{}\n任务与某条描述相符时，先 {} 读取对应 SKILL.md 正文再动手；用户输入 /技能名 会全文挂载。\n可用条目（输入 /技能名 参数 调用）：",
                skills_root.display(),
                "read（或 cat）",
            );
            let mut n = 0;
            for e in rd.flatten() {
                if let Ok(raw) = std::fs::read_to_string(e.path().join("SKILL.md")) {
                    // 索引只取 name + description + 正文里的二级标题（不铺全文）：
                    // 采纳候选常把新做法追加进已有 SKILL.md 的新小节；只给 description 会让新能力隐形。
                    let (name, description, _category, body) =
                        crate::routes::skills::parse_skill_md(&raw);
                    if !name.is_empty() && !off.contains(&name) {
                        let mut heads: Vec<String> = Vec::new();
                        for line in body.lines() {
                            if let Some(h) = line.trim().strip_prefix("## ") {
                                let h = h.trim();
                                if !h.is_empty() && !heads.iter().any(|x| x == h) {
                                    heads.push(h.chars().take(32).collect());
                                }
                            }
                        }
                        let has = if heads.is_empty() {
                            String::new()
                        } else {
                            format!("（含：{}）", heads.into_iter().take(4).collect::<Vec<_>>().join(" / "))
                        };
                        idx.push_str(&format!("\n- /{name}：{description}{has}"));
                        n += 1;
                    }
                }
            }
            if n > 0 {
                let idx = cap_inject(idx, env_cap("REAL_SKILL_IDX_CAP", crate::agent::history::th::INJECT_SKILL_IDX_CHARS), "技能索引");
                memory_ctx = if memory_ctx.is_empty() { idx } else { format!("{memory_ctx}\n\n{idx}") };
            }
        }
    }
    if !path_facts.is_empty() {
        memory_ctx = if memory_ctx.is_empty() {
            path_facts
        } else {
            format!("{path_facts}\n{memory_ctx}")
        };
    }
    if !target_anchor.is_empty() {
        memory_ctx = if memory_ctx.is_empty() {
            target_anchor
        } else {
            format!("{target_anchor}\n\n{memory_ctx}")
        };
    }
    // 记忆作用域：`shared`（按工作区跨会话共享）| `session`（只在本任务可见）。
    let memory_shared = crate::db::repos::memory_scope_shared_for(&ctx.pool, Some(session_id)).await;
    if memory_shared {
        let dir = crate::path::data_root::scripts_dir().display().to_string();
        let idx = crate::path::data_root::scripts_index(10);
        // 索引**直接列出**（不让模型花一次调用去查——那正是"纪律写了却不生效"的形态）。
        let hint = if idx.is_empty() {
            format!(
                "【常用脚本库】{dir}（暂无现成脚本）\n要写脚本时，把**通用**的存进这个目录\
（首行 docstring 写「名字 · 用途」），后续所有会话/项目共享。"
            )
        } else {
            format!(
                "【常用脚本库】{dir}\n现有：{idx}\n用法 `python {dir}/<名>.py --help`；\
先用现成的、没有再写——写完把**通用**脚本存回该目录（首行 docstring 写「名字 · 用途」）。"
            )
        };
        memory_ctx = if memory_ctx.is_empty() { hint } else { format!("{memory_ctx}\n\n{hint}") };
    }
    // 结构树并入（任务启动即见真实目录树，杜绝凭记忆猜层级）
    if !struct_tree.is_empty() {
        memory_ctx = if memory_ctx.is_empty() {
            struct_tree
        } else {
            format!("{struct_tree}\n\n{memory_ctx}")
        };
    }
    // 长期知识现状（`longterm/` 三类）—— 同【常用脚本库】口径：内容直接列出，
    if memory_shared {
        if let Ok(Some(ws)) = crate::db::repos::get_session_workspace(&ctx.pool, session_id).await {
            let lt = crate::agent::memory::journal::longterm_block(
                &ws,
                crate::agent::memory::journal::LONGTERM_INJECT_CHARS,
            );
            if !lt.is_empty() {
                memory_ctx = if memory_ctx.is_empty() {
                    lt
                } else {
                    format!("{lt}\n\n{memory_ctx}")
                };
            }
        }
    } else {
        // 隔离模式（`memory_scope=session`）：longterm 文件仍在磁盘上（它按**项目**存，
        let off = "【长期记忆】本任务**已停用**（隔离模式）：不要读写 `longterm/` 下的文件，\
                   也不要引用其它任务的结论 —— 本次从零开始。";
        memory_ctx = if memory_ctx.is_empty() {
            off.to_string()
        } else {
            format!("{off}\n\n{memory_ctx}")
        };
    }

    // 动态记忆统一路由（Memory Router）：本地经验(Engram/语义命中) / 上轮未决(摘要卡 open) /
    // 工作流卡(Qualify+归因加权) / 工具记忆 —— 统一打分、去重、按总字符预算择优注入；
    // 同时记下本轮注入项，回合结束由 router::attribute 回写成功/失败（好卡加权、坏卡隔离）。
    // 自适应装配：按场景与缓存命中率决定预算/预取/验证强度；登记后 router 读同一份预算。
    {
        let hit = crate::agent::memory::warmup::hit_rate();
        let pressure_high = user_input.chars().count() > 6000;
        let d = crate::agent::memory::adaptive::decide(&user_input, hit, pressure_high);
        let prefetch_n = d.prefetch_n;
        crate::agent::memory::adaptive::remember(session_id, d);
        // 预取只入缓存、不注入 prompt（护住前缀缓存）；后台跑，不阻塞本轮装配。
        if crate::agent::memory::warmup::enabled() {
            let sid = session_id.to_string();
            let hints = vec![user_input.clone()];
            tokio::spawn(async move {
                let _ = tokio::task::spawn_blocking(move || {
                    crate::agent::memory::warmup::prefetch(&sid, &hints, prefetch_n)
                })
                .await;
            });
        }
    }
    let routed = crate::agent::memory::router::assemble(&ctx.pool, session_id, &user_input).await;
    if !routed.is_empty() {
        memory_ctx = if memory_ctx.is_empty() {
            routed
        } else {
            format!("{routed}\n\n{memory_ctx}")
        };
    }

    // 流式转发器：模型增量 mpsc → 按序 emit；排空后才发 EV_COMPLETE。
    let (stream_tx, mut stream_rx) =
        tokio::sync::mpsc::unbounded_channel::<(&'static str, serde_json::Value)>();
    let fwd_ctx = ctx.clone();
    let fwd_sid = session_id.to_string();
    let fwd_run = run_id.clone();
    let forwarder = tokio::spawn(async move {
        while let Some((kind, payload)) = stream_rx.recv().await {
            let _ = crate::sse::emit(&fwd_ctx, &fwd_sid, kind, crate::sse::with_run(payload, &fwd_run))
                .await;
        }
    });

    // 系统前缀：共用纪律块 → Agent 卡块（本会话绑定的 Agent；未绑定 = 默认人格）→ 收尾块。
    // 只装配一次（见 ADR 0001：段序即缓存，每轮重算等于把缓存全量作废）。
    let prefix: Arc<str> = {
        let block = match as_agent {
            Some(id) => crate::agent::persona::block_for_agent(id),
            None => crate::agent::persona::block_for_session(&ctx.pool, session_id).await,
        };
        let base = crate::agent::context::system_prefix(block.as_deref());
        let mode = ctx.settings.read().await.agent_mode.clone();
        if mode == "freehand" {
            Arc::from(format!(
                "{base}

【FreeHand 自主模式】本轮工具：run（自由命令）+ recall_experience（只读查经验/代码位置）+ search_history（回查本会话旧回合原文包）+ evaluate（取评价体系判据并算证据覆盖）。
你自己决定怎么查、怎么改、怎么验证：优先用 shell/grep/脚本完成，自行设定超时与步骤，不必等现成工具。
开工前若不确定「以前怎么做过 / 踩过什么坑 / 某个符号在哪」→ 先调一次 recall_experience（knowledge=经验做法，code=文件:行号:符号）再动手，别凭记忆猜或盲搜几十轮。
要旧回合的原话/命令/报错细节（摘要卡被压掉的部分）→ search_history 查原文包，再 read 全文。
做 DAW 功能/对标 Cubase/验收方案 → 先 evaluate 取判据；交付前再用 evidence（命令输出/测试/对拍数值）跑一次覆盖，未覆盖的写进 blocking。
改 Real 自身源码或配置时仍会经过 realGuard 提醒。"
            ))
        } else {
            Arc::from(base)
        }
    };
    // 本轮账记在谁名下：房间按**发言者**记，不按会话的房主记 ——
    // 否则"按 Agent 的花费"会把整间房的账都算到主持人头上。
    let accountant = match as_agent {
        Some(id) => id.to_string(),
        None => crate::db::repos::get_session_agent_id(&ctx.pool, session_id)
            .await
            .ok()
            .flatten()
            .unwrap_or_default(),
    };

    let loop_ = Loop {
        ctx,
        session_id: session_id.to_string(),
        run_id: run_id.clone(),
        model,
        effort,
        prefix,
        image_blocks,
        tools: ctx.registry.tools(),
        history,
        history_last_user_id,
        memory_ctx,
        goal_line: user_input.split("\n\n").next().unwrap_or(&user_input).trim().to_string(),
        cancel: cancel.clone(),
        cost: cost.clone(),
        reasoning_emitter: crate::sse::gate::StreamEmitter::new(crate::sse::EV_REASONING, stream_tx.clone()),
        message_emitter: crate::sse::gate::StreamEmitter::new(crate::sse::EV_MESSAGE, stream_tx.clone()),
        tx: stream_tx,
    };
    // 流式发射器自己做时间窗合并（见 sse/gate.rs），需要定时器把"停顿期的滞留缓冲"冲出去。
    loop_.reasoning_emitter.arm_ticker();
    loop_.message_emitter.arm_ticker();

    let outcome = loop_.spin().await;
    // ── 进度上报（收尾）：无论成功失败都落一条终态，面板据此把点从蓝变绿/红 ──
    // 挂在 `spin()` 的**唯一返回处**（函数内有多个 `return`，落到这里才算收口）。
    {
        let ws = loop_.workspace_root().await;
        let tag = crate::agent::progress::tag_for(session_id);
        match &outcome {
            Ok((_, rounds, _, _)) => {
                crate::agent::progress::finish(&ws, &tag, true, *rounds as usize, "完成")
            }
            Err(_) => crate::agent::progress::finish(&ws, &tag, false, 0, "失败"),
        }
    }
    // ★ 先停两路定时冲刷表，再 drop 循环体 —— 顺序是硬性的。
    loop_.reasoning_emitter.shutdown().await;
    loop_.message_emitter.shutdown().await;
    drop(loop_);
    let _ = forwarder.await;

    match outcome {
        Ok((answer, _rounds, tool_calls, changed)) => {
            let (llm_calls, cost_yuan, ratio, peak_tag, in_tok, out_tok, cached_tok, raw_cost) = {
                let c = cost.lock().unwrap_or_else(|e| e.into_inner());
                // 计价标签：一口价=flat；峰谷按倍率标 peak/offpeak。
                let tag = if crate::pricing::is_flat_pricing(&billing_model) {
                    "flat".to_string()
                } else {
                    let m = crate::pricing::current_multiplier();
                    if m > 1.0 {
                        format!("peak:{m:.0}")
                    } else {
                        "offpeak".to_string()
                    }
                };
                (
                    c.call_count,
                    crate::cost::CostTracker::round_to_fen(c.total_yuan()),
                    c.cache_hit_ratio(),
                    tag,
                    c.total_input_tokens,
                    c.total_output_tokens,
                    c.total_cache_hit_tokens,
                    c.total_yuan(),
                )
            };
            let _ = crate::sse::emit(ctx, session_id, crate::sse::EV_COMPLETE, crate::sse::with_run(json!({
                "model": billing_model,
                "answer": answer,
                "tool_count": tool_calls,
                "llm_calls": llm_calls,
                "cost_yuan": cost_yuan,
                "peak_tag": peak_tag,
                "cache_hit_ratio": ratio,
                "changed_files": changed,
                "plan_steps": [],
            }), &run_id)).await;
            let _ = crate::agent::memory::store_conversation_roll(&ctx.pool, session_id, &user_input, &answer).await;
            // 项目进度卡：每轮收尾追加一行**客观事实**（日期 + 请求 + 改动数 + commit）。
            // 只记事实、不写摘要：摘要会漂，"改了 12 个文件、commit 9f3c2ab"不会。
            if let Some(ws) = crate::db::repos::get_session_workspace(&ctx.pool, session_id)
                .await
                .ok()
                .flatten()
            {
                let commit = crate::agent::memory::cognition::git_commit(&ws);
                if let Err(e) = crate::agent::memory::cognition::record_round(
                    &ws,
                    &user_input,
                    changed.len(),
                    commit.as_deref(),
                ) {
                    tracing::warn!(error = %e, workspace = %ws, "项目进度卡写入失败（不影响本轮）");
                }
            }
            // 轮任务日志：结论要点 + 激活关键词 + **本轮用量**入 turn_logs。
            // 用量必须落库：内存里的 CostTracker 随会话结束消失，账本卡片全靠这一行。
            {
                let agent_id = accountant.clone();
                let usage = crate::agent::memory::turn_log::TurnUsage {
                    cost_yuan: raw_cost,
                    input_tokens: in_tok as i64,
                    output_tokens: out_tok as i64,
                    cached_tokens: cached_tok as i64,
                    agent_id,
                    model: billing_model.clone(),
                };
                let _ = crate::agent::memory::turn_log::record_turn(
                    &ctx.pool, session_id, &user_input, &answer, &changed, &usage,
                )
                .await;
                // 结果归因：本轮注入的记忆卡/工具 → 成功计数（好卡加权）
                crate::agent::memory::router::attribute(&ctx.pool, session_id, true).await;
                // 执行轨迹落盘：目标 / 场景 / 判据 / 证据 / 奖励 / 结果 —— 后训练数据的最小单元。
                {
                    let sc = crate::agent::eval::detect_scenario(&user_input);
                    let mut ev = answer.clone();
                    if !changed.is_empty() {
                        ev.push_str("\n改动文件：");
                        ev.push_str(&changed.join(", "));
                    }
                    crate::agent::eval::record_trajectory(session_id, &user_input, sc, &ev, true, 8);
                }
            }
            // 回合摘要蒸馏：回合结束后台把本轮原文压成摘要卡（不阻塞主路径）；装配时窗口外回合用它替换原文。
            // 便宜模型、不阻塞本轮；装配期改写闸门放行时窗口外回合即用它替换原文。
            if crate::agent::memory::turn_digest::enabled() {
                let st = ctx.clone();
                let sid = session_id.to_string();
                tokio::spawn(async move {
                    crate::agent::memory::turn_digest::on_turn_end(&st, &sid).await;
                });
            }
            // 工作流经验卡：本轮真实执行过程 → 「这类事怎么做」（步骤/注意/验证）——
            // 后台提炼、按同类任务检索注入（turn_workflows 表，session_id='' 为 WorkBuddy 全局种子）。
            if crate::agent::memory::turn_workflow::enabled() {
                let st = ctx.clone();
                let sid = session_id.to_string();
                tokio::spawn(async move {
                    crate::agent::memory::turn_workflow::on_turn_end(&st, &sid).await;
                });
            }
            // 工具记忆：本轮 tool_calls 累计到 tool_usage（高频辅助工具/脚本后续自动晋升固定工具）
            if crate::agent::memory::tool_memory::enabled() {
                let st = ctx.clone();
                let sid = session_id.to_string();
                tokio::spawn(async move {
                    crate::agent::memory::tool_memory::on_turn_end(&st, &sid).await;
                });
            }
            // 真动过文件才叫任务：闲聊与纯问答不占用任务名与板块标签
            if !changed.is_empty() {
                crate::agent::naming::apply(&ctx.pool, session_id, &user_input).await;
                // 板块标签：从本轮改过的路径推断「这件事属于哪一块」（聊天面板/Agent 内核/话术…），
                if let Some(area) = crate::agent::naming::area_from_paths(&changed) {
                    let _ = crate::db::repos::set_session_area(&ctx.pool, session_id, &area).await;
                }
            }
            // 自动沉淀（只读版）：后台跑复盘，候选经验推给前端看，不落盘、不阻塞本轮结束。
            {
                let st = ctx.clone();
                let sid = session_id.to_string();
                let ui = user_input.to_string();
                let ans = answer.clone();
                // 用 billing_model（= 本轮模型的克隆，见 153 行）——`model` 自身已 move 进 Runner
                let mdl = billing_model.clone();
                let aux_model = {
                    let s = ctx.settings.read().await;
                    crate::config::settings::cheap_model(&s, &mdl)
                };
                tokio::spawn(async move {
                    crate::agent::evolution::maybe_suggest(&st, &sid, &ui, &ans, tool_calls as usize, &aux_model).await;
                });
            }
            {
                let st = ctx.clone();
                let sid = session_id.to_string();
                let ui = user_input.to_string();
                let ans = answer.clone();
                let mdl = billing_model.clone();
                let aux_model = {
                    let s = ctx.settings.read().await;
                    crate::config::settings::cheap_model(&s, &mdl)
                };
                tokio::spawn(async move {
                    crate::agent::session_title::maybe_update_title(&st, &sid, &ui, &ans, &aux_model).await;
                });
            }
            Ok(AgentOutcome { answer })
        }
        Err(e) => {
            // 结果归因：本轮注入的记忆卡/工具 → 失败计数（坏卡降权/隔离）
            crate::agent::memory::router::attribute(&ctx.pool, session_id, false).await;
            {
                let sc = crate::agent::eval::detect_scenario(&user_input);
                crate::agent::eval::record_trajectory(session_id, &user_input, sc, &e.to_string(), false, 8);
            }
            // 取消类错误保持静默（终态由路由层 EV_CANCELLED 独占），只上抛防双卡。
            if !cancel.is_cancelled() {
                let _ = crate::sse::emit(ctx, session_id, crate::sse::EV_ERROR, crate::sse::with_run(json!({
                    "message": e.to_string(),
                }), &run_id)).await;
            }
            Err(e)
        }
    }
}

// 循环本体（三相自旋）

/// 事实账本：循环全程只记录，不判定
struct Ledger {
    goal: String,
    items: Vec<InputItem>,
    rounds: u32,
    changed_files: Vec<String>,
    pub tool_trace: Vec<(String, bool)>,
    #[allow(dead_code)]
    plan_steps: Vec<Value>,
    bad_rounds: u32,
    /// 空转熔断计数：连续结构性空响应（1-token 死循环特征）≥6 即熔断；与 bad_rounds 语义不同。
    empty_spins: u32,
    /// 旁白记账：连续几轮「有工具调用、一句正文都没有」——用户眼前只剩卡片，见 `agent::narration`。
    silent_rounds: u32,
    last_mirror: u32,
    pending_tail: Option<String>,
    last_edit_preflight: u32,
    finished: bool,
    /// 行动事实：最近一次 write/modify 成功的轮次（0=从未）
    last_edit_round: u32,
    write_mark: std::time::SystemTime,
    /// 任务起点（供自动验证取"本任务写过的文件"）
    task_start: std::time::SystemTime,
    /// 上次自动验证的水位（工作树口径）
    last_verify_mark: std::time::SystemTime,
    /// 工作树扫描不可用（目录过大）——本任务内不再重试，避免每轮白付扫描成本
    wt_unavailable: bool,
    /// 编辑账：(edit_id, file, sig, round)——同签名 ≥2 次 = 重复提交；同文件不同位置是正常节奏。
    edit_ledger: Vec<(String, String, u64, u32)>,
    edit_seq: u32,
    /// 阅读账：文件 → (首读轮次, 读取次数)——重复 read 从不可见变可见
    read_memo: std::collections::HashMap<String, (u32, u32)>,
    stall_count: u32,
    /// 久探不产提醒是否已发过（动手一次即复位，允许再提醒）
    idle_hinted: bool,
    /// 交账宽限计数：止损触底后，先注「交账指令」再收口的缓冲轮数（有新的实体进展即清零）。
    stall_grace: u32,
    /// 分相计时累计（毫秒）：[0]=决策相（含 LLM 流式），[1]=执行+治理+镜像相。
    phase_ms: [u64; 2],
    /// 最近一次探索进展轮次（0=从未）——本轮是否探索进展用它 == rounds 判定
    last_explore_round: u32,
    /// 本任务读过的文件集合（判「首读新文件」：不在集合里的 read 才算探索进展）
    read_seen: std::collections::HashSet<String>,
    /// 上一次 run 命令参数签名（同签名重跑不算探索进展）
    last_run_sig: u64,
    /// 其它「有动作/新信息」工具的上次参数签名（按工具名分槽）：computer / list / search /
    /// web_fetch / web_search —— 新签名才算探索进展，同参数重复调用不算。
    action_sigs: std::collections::HashMap<String, u64>,
    /// 只读收窄态：连续零进展达收窄档后进入——禁 write/modify/run，逼收束总结或向用户提问。
    narrowed: bool,
    /// 路径证据账：已实证存在的目录/文件（防路径漂移）。
    path_map: Vec<String>,
    /// 失败账：文件 → (失败次数, 最近错误类型)——同文件连败对模型可见。
    same_file_fails: std::collections::HashMap<String, (u32, String)>,
    /// 复现账：模型写的复现脚本路径——后端自动重跑它的依据
    repro_script: Option<String>,
    /// 复现最近状态：Some((轮次, 是否仍崩溃))——None = 从未运行
    repro_last: Option<(u32, bool)>,
    /// 复现脚本的工作目录（模型首次运行时记录，自动复现沿用）
    repro_cwd: Option<String>,
    /// 任务内轮间治理：上次探针的 (轮次, 历史字节) —— 供弹性水位算"真实每轮增量"。
    last_midgov: Option<(u32, usize)>,
    /// 输出语言（全局设置）：本 run 内冻结，供帧声明与语言锚共用。
    lang: crate::agent::output_lang::OutputLang,
}

struct Loop<'a> {
    ctx: &'a AppState,
    session_id: String,
    run_id: String,
    model: String,
    effort: String,
    /// 本轮的系统前缀（共用纪律块 → Agent 卡 → 收尾块，见 ADR 0001）。
    /// 装配一次、整轮复用：它必须逐字节稳定，任何"每轮重算"都会让缓存归零。
    prefix: Arc<str>,
    image_blocks: Vec<Value>,
    tools: Vec<crate::model::types::ToolDef>,
    history: Vec<InputItem>,
    /// 当轮用户轮的库内行 id（`build_history` 交出来）—— 当轮帧写回用，见其文档。
    /// ⚠️ 09-25 起**不再用于写回库**（见 `spin()` 里那段说明：当轮帧写回会造成中段改写、打碎前缀缓存）。
    /// 保留是因为它由装配层传入、改动调用签名收益极低，且诊断/回放路径仍可能需要"当轮消息的库内 id"。
    /// 该会话实测每轮重算 ~147K token —— 写回是主因，故先切读写、留着 id 备用。
    #[allow(dead_code)]
    history_last_user_id: Option<String>,
    memory_ctx: String,
    goal_line: String,
    cancel: tokio_util::sync::CancellationToken,
    cost: Arc<std::sync::Mutex<crate::cost::CostTracker>>,
    reasoning_emitter: crate::sse::gate::StreamEmitter,
    message_emitter: crate::sse::gate::StreamEmitter,
    tx: tokio::sync::mpsc::UnboundedSender<(&'static str, serde_json::Value)>,
}

/// 运行产物：(答案, 轮次, 工具调用数, 改动文件)
type Spin = AppResult<(String, u32, u32, Vec<String>)>;

/// 构造当轮帧条目（`user` 角色，但内容以【本轮用户输入】开头 ⇒ `is_round_frame` 认得它，
/// 归档/裁剪/瘦身都不会把它当回合起点）。
///
/// 单独成函数是为了能被测试钉住 —— 这条不变式（历史前缀不改写、帧只追加）决定跨轮缓存命中率。
fn round_frame_item(frame_text: String, image_blocks: &[Value]) -> InputItem {
    let mut blocks = vec![json!({"type": "input_text", "text": frame_text})];
    blocks.extend(image_blocks.iter().cloned());
    InputItem::Message {
        role: "user".into(),
        content: json!(blocks),
        tool_calls: None,
    }
}

/// 插话附件（0027）：{meta, blocks, ctx} —— 与 /api/sessions/{id}/interject 落库结构对应。
#[derive(Default)]
struct InterjectionAtt {
    meta: Vec<Value>,
    blocks: Vec<Value>,
    ctx: Vec<String>,
}

fn parse_interjection_att(raw: Option<&str>) -> InterjectionAtt {
    let Some(s) = raw else {
        return InterjectionAtt::default();
    };
    let Ok(v) = serde_json::from_str::<Value>(s) else {
        return InterjectionAtt::default();
    };
    InterjectionAtt {
        meta: v.get("meta").and_then(|x| x.as_array()).cloned().unwrap_or_default(),
        blocks: v.get("blocks").and_then(|x| x.as_array()).cloned().unwrap_or_default(),
        ctx: v
            .get("ctx")
            .and_then(|x| x.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default(),
    }
}

/// 上下文构成快照：请求各段按字节拆分（相对拆分够用，绝对值以 llm.usage 为准）。
fn context_snapshot(
    instructions_bytes: usize,
    tools: &[crate::model::types::ToolDef],
    items: &[InputItem],
) -> Value {
    fn bytes<T: serde::Serialize>(v: &T) -> usize {
        serde_json::to_string(v).map(|j| j.len()).unwrap_or(0)
    }
    let (mut msgs, mut tool_out, mut reasoning, mut calls) = (0usize, 0usize, 0usize, 0usize);
    for it in items {
        match it {
            InputItem::Message { .. } => msgs += bytes(it),
            InputItem::Raw(_) | InputItem::FunctionCallOutput { .. } => tool_out += bytes(it),
            InputItem::Reasoning { .. } => reasoning += bytes(it),
            InputItem::FunctionCall { .. } => calls += bytes(it),
        }
    }
    json!({
        "instructions_bytes": instructions_bytes,
        "tools_bytes": bytes(&tools),
        "messages_bytes": msgs,
        "tool_output_bytes": tool_out,
        "reasoning_bytes": reasoning,
        "call_def_bytes": calls,
        "history_bytes": msgs + tool_out + reasoning + calls,
        "items": items.len(),
    })
}

impl Loop<'_> {
    /// 本 run 的事件出口（唯一）：所有事件自动带上 run 身份。
    async fn emit(&self, kind: &str, payload: Value) {
        let _ = crate::sse::emit(
            self.ctx,
            &self.session_id,
            kind,
            crate::sse::with_run(payload, &self.run_id),
        )
        .await;
    }

    async fn spin(&self) -> Spin {
        let max_rounds = crate::config::settings::tuning()
            .max_rounds
            .load(std::sync::atomic::Ordering::Relaxed);
        // 输出语言（全局设置）：本 run 读一次，供 #frame 声明与语言锚共用。
        let lang = crate::agent::output_lang::load(&self.ctx.pool).await;
        // 任务内轮间治理间隔：**默认关闭（0）**，0=关。
        let midgov_interval: u32 = std::env::var("REAL_MIDGOVERN_INTERVAL")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut st = Ledger {
            goal: self.goal_line.clone(),
            items: Vec::new(),
            rounds: 0,
            changed_files: Vec::new(),
            tool_trace: Vec::new(),
            plan_steps: Vec::new(),
            bad_rounds: 0,
            empty_spins: 0,
            silent_rounds: 0,
            last_mirror: 0,
            pending_tail: None,
            last_edit_preflight: 0,
            finished: false,
            last_edit_round: 0,
            write_mark: std::time::SystemTime::now(),
            task_start: std::time::SystemTime::now(),
            last_verify_mark: std::time::SystemTime::now(),
            wt_unavailable: false,
            edit_ledger: Vec::new(),
            edit_seq: 0,
            read_memo: std::collections::HashMap::new(),
            stall_count: 0,
            idle_hinted: false,
            stall_grace: 0,
            phase_ms: [0, 0],
            last_explore_round: 0,
            read_seen: std::collections::HashSet::new(),
            last_run_sig: 0,
            action_sigs: std::collections::HashMap::new(),
            narrowed: false,
            path_map: Vec::new(),
            same_file_fails: std::collections::HashMap::new(),
            repro_script: None,
            repro_last: None,
            repro_cwd: None,
            last_midgov: None,
            lang,
        };
        // 前缀起点：历史 + 目标 + 记忆上下文（append-only，只追加）
        st.items.extend(self.history.iter().cloned());
        // goal 组装：静态模板在外、动态值后置（前缀缓存友好）；话术全部来自 prompts 资产
        let memory = if self.memory_ctx.trim().is_empty() {
            String::new()
        } else {
            crate::agent::context::render(
                &crate::agent::context::section(
                    include_str!("../../../prompts/workflow/round_frame.md"),
                    "memory",
                ),
                &[("memory", &self.memory_ctx)],
            )
        };
        // ── 当轮帧落位：**永远追加**，绝不改写历史末条 ──
        //
        // 旧实现把帧**写进**历史末条那条 user（`*content = frame`），理由是「语义等价、省字节」。
        // 但它每轮都在前缀中段动一个字节，而缓存是逐字节前缀匹配 —— 断点之后整段作废。
        // 日志实证（cache-probe 对齐）：`first=0 prev_len=354 replaced=354 old_tail=964170`，
        // 上一轮载荷 items[0] 是 82B 帧、本轮重建 items[0] 是 350KB 原话 ⇒ 15 万 token 全额 miss。
        //
        // 改为追加后，帧落在**末尾**：历史（含当轮原话）逐字节可复用，只有帧及其之后重算。
        // 原话已在场时帧内不再重复它（`{goal}` 换成占位），所以**字节量不变** ——
        // 这是纯收益：省下的 miss 是十几万 token，付出的只是多一条消息的分隔。
        let goal_in_history = matches!(
            st.items.last(),
            Some(InputItem::Message { role, .. }) if role == "user"
        );
        let goal_var: &str = if goal_in_history {
            "（同上一条用户消息——那就是本轮原话，这里只补本轮的上下文与规范）"
        } else {
            st.goal.as_str()
        };
        let frame_text = crate::agent::context::render(
            &crate::agent::context::section(
                include_str!("../../../prompts/workflow/round_frame.md"),
                "frame",
            ),
            &[
                ("goal", goal_var),
                ("memory", &memory),
                // 输出语言：全局设置，每 run 读一次（值只进 dynamic 区，见 output_lang.rs）
                ("lang", lang.frame_line()),
                // 域装配：基础契约 + 命中域的工作流话术（内核零域知识）——
                // 用 `st.goal` 选域，不受上面 `goal_var` 的占位影响。
                ("contract", &contract_for(&st.goal)),
            ],
        );
        let frame_item = round_frame_item(frame_text, &self.image_blocks);
        // **先存档再发送**：下一轮重建要按锚点把这一帧原样插回原位，晚一步就白存。
        // 存档失败不拦任务——代价只是那一轮的前缀作废一次（比中断任务便宜得多）。
        if let Some(anchor) = self.history_last_user_id.as_deref() {
            match serde_json::to_string(&frame_item) {
                Ok(js) => {
                    if let Err(e) = crate::db::repos::put_round_frame(
                        &self.ctx.pool,
                        &self.session_id,
                        anchor,
                        &js,
                    )
                    .await
                    {
                        tracing::warn!(
                            session = %self.session_id,
                            error = %e,
                            "帧存档失败：下一轮前缀会从帧的位置起整段失效"
                        );
                    }
                }
                Err(e) => tracing::warn!(error = %e, "帧序列化失败（不影响本轮发送）"),
            }
        }
        st.items.push(frame_item);
        // ⚠️ 09-25：**帧不写回库**（原实现见 git 历史）。库里保持 `chat.rs` 落库的原始用户输入，
        // 于是历史是纯 append-only，`trim_stale_frames` 找不到分界标记 → 自然退化为 no-op。
        // 当轮帧只在内存里追加在末尾：下一轮重建时它不存在，但它在**最末尾**，
        // 被顶掉的只是它自己那几 KB（日志归类为「一次性便条，非浪费」）。
        // 前端读到的仍是用户原话，`.localUserOf` 剥不剥都不影响显示。

        // ── 进度上报（起手）：让右侧栏「进度」页看见 agent 自己在跑什么 ──
        // 与外部长活（渲染 / 转写）共用同一份快照 —— 契约见 `agent::progress` 模块头，
        // 面板**零改动**即可显示。工作区**只在这一处解析一次**，循环内复用。
        let prog_ws = self.workspace_root().await;
        let prog_tag = crate::agent::progress::tag_for(&self.session_id);
        crate::agent::progress::report(
            &prog_ws,
            &prog_tag,
            crate::agent::progress::Patch {
                title: Some(self.goal_line.as_str()),
                state: "running",
                n_done: 0,
                what: "起手",
            },
        );

        // 主循环头硬检查取消：取消即退出，杜绝残流交错。
        while !st.finished && st.rounds < max_rounds && !self.cancel.is_cancelled() {
            st.rounds += 1;

            // ── 进度上报（每轮）：轮次即进度，what 给出当前在干什么 ──
            // 读-改-写一份几 KB 的本地文件，开销远小于一轮模型调用；失败也不打断任务。
            crate::agent::progress::report(
                &prog_ws,
                &prog_tag,
                crate::agent::progress::Patch {
                    title: None,
                    state: "running",
                    n_done: st.rounds as usize,
                    what: "执行中",
                },
            );

            // ── 分相计时起点（观测埋点）──
            let t_phase_round = std::time::Instant::now();

            // ── 插话注入：用户运行中发言作为真实用户消息注入对话流 ──
            self.inject_pending_interjections(&mut st).await;

            // 状态镜像（护栏家族·成功空转）：只反射事实，不指路不判定
            self.mirror_if_stuck(&mut st, max_rounds).await;

            // ── 决策相：上下文进 → 模型表态（≤1 LLM）──
            let resp = {
                // take() 而非 clone()：尾部提示是一次性的，留在原位会让它此后每轮重复注入。
                let tail = st.pending_tail.take();
                if let Some(t) = &tail {
                    st.items.push(InputItem::user_message(t));
                }
                let r = self.decide(&st.items).await;
                if tail.is_some() {
                    st.items.pop();
                }
                match r {
                    Ok(v) => v,
                    Err(e) if is_upstream_unavailable(&e) => {
                        tracing::warn!(session = %self.session_id, error = %e,
                                       round = st.rounds, "上游连续不可用：重试耗尽，优雅收口（不判死任务）");
                        return self.terminate(&mut st, &format!(
                            "上游连续不可用（已自动重试多次仍未成功）——\
这不是模型或任务的问题，已把当前进度交付。等上游恢复后**直接回复『继续』**即可带断点续跑。\
（原始错误：{e}）")).await;
                    }
                    Err(e) => return Err(e),
                }
            };

            // ── 决策相结束时点（LLM 流式 + 收敛判定之前）──
            let t_phase_decide = std::time::Instant::now();
            let dropped_imgs = Self::drop_ephemeral_attachments(&mut st);
            if dropped_imgs > 0 {
                tracing::debug!(
                    session = %self.session_id,
                    round = st.rounds,
                    dropped = dropped_imgs,
                    "摘掉上一轮回灌的图片附件（只活一次请求）"
                );
            }

            // ── 收敛相：纯文本 = 答案（模型自决）；空响应 = 坏轮 ──
            if let Some(outcome) = self.maybe_converge(&mut st, &resp).await? {
                return Ok(outcome);
            }

            // ── 执行相：0 LLM（协议归一 → 官方契约回灌 → 逐个执行）──
            let round_ok = self.execute_round(&mut st, resp).await?;

            // ── 自动复现：源码修改落地的轮次，后端自动
            if let Some(script) = st.repro_script.clone() {
                if st.last_edit_round == st.rounds {
                    let call_id = format!("repro_auto_{}", st.rounds);
                    let fc = FunctionCall {
                        call_id,
                        name: "run".into(),
                        arguments: json!({
                            "command": format!("python {}", script),
                            "cwd": st.repro_cwd.clone().unwrap_or_else(|| ".".into()),
                        })
                        .to_string(),
                    };
                    let _ = self.execute_one(&mut st, &fc).await;
                }
            }

            let wt_written: Vec<String> = if st.wt_unavailable {
                Vec::new()
            } else {
                let root = self.workspace_root().await;
                match crate::wt::written_since(&root, st.last_verify_mark) {
                    Some(v) => v,
                    None => {
                        st.wt_unavailable = true;
                        Vec::new()
                    }
                }
            };
            let verify_due = st.last_edit_round == st.rounds || !wt_written.is_empty();
            if verify_due && st.repro_script.is_none() && verify_auto_enabled() {
                let mut verify_input: Vec<String> = st.changed_files.clone();
                verify_input.extend(wt_written.iter().cloned());
                if let Some(plan) = crate::tools::verify::plan_for(&verify_input) {
                    st.last_verify_mark = std::time::SystemTime::now();
                    let call_id = format!("verify_auto_{}", st.rounds);
                    let fc = FunctionCall {
                        call_id,
                        name: "run".into(),
                        arguments: json!({
                            "command": plan.command.clone(),
                            "cwd": if plan.root.is_empty() { st.repro_cwd.clone().unwrap_or_else(|| ".".into()) } else { plan.root.clone() },
                            "reason": format!("编辑后自动验证（{}·后端不变量）", plan.kind),
                            "timeout": 180,
                        })
                        .to_string(),
                    };
                    let _ = self.execute_one(&mut st, &fc).await;
                } else if let Some(hint) =
                    crate::tools::verify::declared_reject_hint(&verify_input)
                {
                    st.pending_tail = Some(match st.pending_tail.take() {
                        Some(prev) => format!("{prev}\n{hint}"),
                        None => hint,
                    });
                }
            }

            // 坏轮记账：成功即清零；仅镜像数据，终止只剩轮次上限。
            self.note_bad_round(&mut st, round_ok);

            // ── 任务内轮间治理：每 N 轮**探一次**（govern_in_task 自带**水位**闸门 ——
            if midgov_interval > 0 && st.rounds % midgov_interval == 0 {
                // 先取当前水位再调闸门：`prev` 交的是**上次探针**的 (轮次, 字节)，
                let now_bytes = crate::agent::history::intake_bytes_of(&st.items);
                // 记账尺子必须与 `record_rewrite` 内部一致（`items_bytes`），
                let before_bytes = crate::agent::history::items_bytes(&st.items);
                let saved = crate::agent::history::govern_in_task(
                    &mut st.items,
                    st.rounds,
                    max_rounds,
                    st.last_midgov,
                );
                st.last_midgov = Some((st.rounds, now_bytes));
                if saved > 0 {
                    crate::agent::history::record_rewrite(
                        &self.ctx.pool,
                        &self.session_id,
                        "intask",
                        before_bytes,
                        &st.items,
                    )
                    .await;
                    // 合计口径：含**工具输出 / 重复读 / 思考**三段，别把某一段当成全部。
                    tracing::info!(
                        session = %self.session_id, round = st.rounds, saved_bytes = saved,
                        "任务内轮间治理：旧条目已按预算改写（合计：工具输出/重复读/思考）"
                    );
                }
            }

            // 进展三态：
            //  - 改了文件（write/modify 成功）→ 实体进展：清零 + 解除收窄/宽限/久探标记；
            //  - 探索有真新东西（首读新文件 / 新 run 命令 / 新的 computer·检索动作）→ 也算进展：
            //    清零 + 解除只读收窄。以前只有「改文件」才解收窄，而收窄期间 write/modify/run
            //    全被拦 —— 收窄一旦进入就永远解不开（文案写的「自动解除」是空话）。
            //  - 都没有 → stall_count += 1。
            if st.last_edit_round == st.rounds {
                st.stall_count = 0;
                st.stall_grace = 0;
                st.narrowed = false;
                st.idle_hinted = false;
            } else if st.last_explore_round == st.rounds {
                st.stall_count = 0;
                st.stall_grace = 0;
                st.narrowed = false;
            } else {
                st.stall_count += 1;
            }
            // 唤醒档：到达阈值那一轮经 pending_tail 注入一次（一次性尾部提示，次轮生效即被 take）
            {
                let warn_at = crate::config::settings::tuning()
                    .stall_warn_rounds
                    .load(std::sync::atomic::Ordering::Relaxed);
                if st.stall_count == warn_at {
                    st.pending_tail = Some(format!(
                        "【停滞唤醒】已连续 {} 轮零新进展（复读旧文件/重跑同命令不算）。必须换策略：\
把当前卡点写出来向用户提问，或换一条路径——不许原样重试，也不许把诊断包装成新尝试。",
                        st.stall_count
                    ));
                    tracing::warn!(
                        session = %self.session_id, round = st.rounds, stall_count = st.stall_count,
                        "停滞唤醒：注入换策略提示"
                    );
                }
            }
            // 久探不产档：与上面那族**互补**——上面管「原地打转」（stall_count 涨），
            // 这里管「一直在读新东西却没动手」（stall_count 恒 0，那族判不到）。只提醒、不停机。
            if !st.idle_hinted {
                let idle_at = crate::config::settings::tuning()
                    .stall_idle_rounds
                    .load(std::sync::atomic::Ordering::Relaxed);
                if let Some(hint) =
                    idle_explore_hint(st.rounds, st.last_edit_round, st.stall_count, idle_at)
                {
                    st.idle_hinted = true;
                    st.pending_tail = Some(hint);
                    tracing::warn!(
                        session = %self.session_id, round = st.rounds,
                        last_edit_round = st.last_edit_round, idle_at,
                        "久探不产：已读多轮未动手，注入催办提醒（不停机）"
                    );
                }
            }

            if let Some(reason) = stall_reason(&st) {
                // 交账宽限（柔性化）：触底不再「一撞就死」，先给 grace 轮让它自己收尾/交账。
                // 宽限内若产出新的实体进展，上面那段已把 stall_count/stall_grace 清零、自动解除。
                let grace_cap = crate::config::settings::tuning()
                    .stall_grace_rounds
                    .load(std::sync::atomic::Ordering::Relaxed);
                if st.stall_grace < grace_cap {
                    st.stall_grace += 1;
                    st.pending_tail = Some(format!(
                        "【交账收尾】已连续 {} 轮零新进展，触底止损已挂起（宽限 {}/{}）。\
从本轮起**停止试探**，只做一件事：把现有发现整理成可交付的结论——\
已查明的部分、卡在哪里、还差什么信息或决定。不要原样重试，也不要另开战线。",
                        st.stall_count, st.stall_grace, grace_cap
                    ));
                    tracing::warn!(
                        session = %self.session_id, round = st.rounds, stall_count = st.stall_count,
                        grace = st.stall_grace, grace_cap,
                        "无进展止损触底：进入交账宽限（先收尾，不立即停机）"
                    );
                } else {
                    tracing::warn!(
                        session = %self.session_id, round = st.rounds,
                        last_edit_round = st.last_edit_round, files = st.changed_files.len(),
                        "无进展止损：宽限用尽，提前收口（不再干到轮次上限）"
                    );
                    return self.terminate(&mut st, reason).await;
                }
            }

            // ── 分相计时累加（观测埋点）：决策相（含 LLM 流式）/ 执行+治理+镜像相 ──
            st.phase_ms[0] += t_phase_decide.duration_since(t_phase_round).as_millis() as u64;
            st.phase_ms[1] += t_phase_decide.elapsed().as_millis() as u64;
        }

        // 收口分流：用户取消走 Err 由外层 cancelled 分支接管，不误报轮次上限。
        if self.cancel.is_cancelled() {
            return Err(AppError::Internal("编排被用户取消".into()));
        }
        // 轮次上限：非收敛终止 = 未完成（陈述，不判定工作质量）
        self.terminate(&mut st, &format!("达到轮次上限（{max_rounds} 轮）")).await
    }

    /// 排空并注入待处理插话：作为真实用户消息追加到对话流末尾，同时发事件让前端在注入点
    /// 渲染内联用户气泡，并把插话落成 messages 行（带 interjection 标记，历史重建可见）。
    /// 返回本次注入的条数。drain_interjections 是原子取走（置 consumed），不会重复注入。
    async fn inject_pending_interjections(&self, st: &mut Ledger) -> usize {
        let inj = match crate::db::repos::drain_interjections(
            &self.ctx.pool,
            &self.session_id,
            st.rounds as i64,
        )
        .await
        {
            Ok(inj) => inj,
            Err(e) => {
                tracing::warn!(session = self.session_id, error = %e, "插话注入失败（不影响本轮）");
                return 0;
            }
        };
        if inj.is_empty() {
            return 0;
        }
        for it in &inj {
            let att = parse_interjection_att(it.attachments.as_deref());
            let mut prompt = format!(
                "【用户插话 · 必须在当前任务里落实】这是用户本人在你干活时直接追加的指令/修正（不是闲聊、不是背景信息）。\
若它与你的原计划冲突，以它为准；若本轮刚开始收尾，先按它调整再交付，并在最终回复里明确回应这条插话：\n{}",
                it.text
            );
            // 附件上下文（图片说明 / 文档预览 / 路径）拼在插话正文后，与普通发送同一口径。
            if !att.ctx.is_empty() {
                prompt.push_str("\n\n");
                prompt.push_str(&att.ctx.join("\n\n"));
            }
            // 带图插话：把 input_image 块隨用户消息送进模型（无块时保持纯字符串，与旧行为一致）。
            let content = if att.blocks.is_empty() {
                json!(prompt)
            } else {
                let mut blocks = vec![json!({"type": "input_text", "text": prompt})];
                blocks.extend(att.blocks.iter().cloned());
                json!(blocks)
            };
            // 口吻必须是「用户本人的直接指令」：旧文案写成「补充说明…不要当作新任务目标」，
            // 模型常把它当背景噪音忽略 —— 插话要的是被落实，不是被记录。
            st.items.push(InputItem::Message {
                role: "user".into(),
                content,
                tool_calls: None,
            });
            // 插话以事件身份进流：前端在注入点渲染内联用户气泡（带附件 meta 供气泡回显图）。
            let mut ev = json!({ "text": it.text, "round": st.rounds });
            if !att.meta.is_empty() {
                ev["attachments"] = json!(att.meta);
            }
            self.emit(crate::sse::EV_USER_INTERJECTION, ev).await;
        }
        // 落成真实 user 消息（带 interjection 标记）：下次历史重建时插话仍在对话里，
        // 不会只剩一次 SSE 气泡、模型下一轮却看不到。按 message_id 回填关联。
        if let Ok(pending) = crate::db::repos::consumed_interjections_without_message(
            &self.ctx.pool,
            &self.session_id,
        )
        .await
        {
            for (iid, text, att_raw) in pending {
                let att = parse_interjection_att(att_raw.as_deref());
                let mut blocks = vec![json!({"type": "input_text", "text": text})];
                blocks.extend(att.blocks.iter().cloned());
                let mut item = json!({
                    "type": "message",
                    "role": "user",
                    "interjection": true,
                    "content": blocks,
                });
                if !att.meta.is_empty() {
                    item["attachments"] = json!(att.meta);
                }
                if let Ok(m) = crate::db::repos::insert_message(
                    &self.ctx.pool,
                    &self.session_id,
                    "user",
                    &text,
                    Some(&serde_json::to_string(&item).unwrap()),
                )
                .await
                {
                    let _ = crate::db::repos::attach_interjection_message(
                        &self.ctx.pool,
                        iid,
                        &m.id,
                    )
                    .await;
                }
            }
        }
        self.emit(
            crate::sse::EV_MESSAGE,
            json!({"text": format!("（已看到你的 {} 条插话，正在并入当前任务）", inj.len())}),
        )
        .await;
        inj.len()
    }

    /// 决策相原子步：组请求（items + tools 字段）→ 流式调用
    async fn decide(&self, items: &[InputItem]) -> AppResult<StreamResult> {
        let items: Vec<InputItem> = crate::agent::history::reconcile_for_request(items);
        // 缓存探针：逐条指纹落日志（定位"两轮第一个不同的条目"；默认摘要，可关）。
        crate::agent::history::cache_probe(&self.session_id, &items, "round");
        // 前缀探针：盯住「instructions + tools」这 32KB 是否漂移。它不在这条 items 路径上，
        crate::agent::history::prefix_probe(
            &self.session_id,
            self.prefix.len(),
            &self.tools,
        );
        // 上下文构成快照（成本度量·一）：每轮请求前拆各段字节并落 ctx.snapshot 事件——
        self.emit(
            crate::sse::EV_CTX_SNAPSHOT,
            context_snapshot(self.prefix.len(), &self.tools, &items),
        )
        .await;
        // 本地编译账本：稳定前缀 / 动态负载分账 + 本地检索命中，落 events 供体检。
        {
            let (hits, inject_chars) = crate::agent::memory::router::last_inject_stats(&self.session_id);
            let ci = crate::context_compiler::CompileInput {
                stable_prefix_chars: self.prefix.chars().count(),
                task_chars: self.goal_line.chars().count(),
                open_items_chars: inject_chars,
                local_hits: hits,
                local_replaced_bytes: inject_chars.saturating_mul(3),
                ..Default::default()
            };
            let view = crate::context_compiler::compile_view(&ci);
            crate::context_compiler::record(&self.ctx.pool, &self.session_id, &view).await;
        }
        let wire = to_wire_items(&items);
        if let Some(why) = crate::model::types::validate_wire_items(&wire) {
            tracing::error!(session = %self.session_id, why = %why, "wire 契约自检不通过（已尝试归一后仍异常）");
            self.emit(
                "wire.violation",
                serde_json::json!({"why": why}),
            )
            .await;
        }
        let req = ResponsesRequest::builder(&self.model)
            .instructions(self.prefix.to_string())
            .input(wire)
            .tools(self.tools.clone())
            .tool_choice(ToolChoice::Auto)
            .reasoning_effort(&self.effort)
            // DeepSeek 用于代码任务 ⇒ 温度取 0 求确定性。
            .temperature(0.0)
            // 单次输出上限：**现读**调优台账（面板「调优」页保存即作用于下一次请求），
            .max_output_tokens(
                crate::config::settings::tuning()
                    .max_output_tokens
                    .load(std::sync::atomic::Ordering::Relaxed),
            )
            .user(&crate::agent::context::cache_user())
            .build();

        let mut on_reasoning = {
            let e = self.reasoning_emitter.clone();
            move |d: &str| e.feed(d)
        };
        let mut on_text = {
            let e = self.message_emitter.clone();
            move |d: &str| e.feed(d)
        };

        // ── 传输断流重试：SSE 中断退避后整调用重来（协议/配额错误不重试；对账本透明）──
        const DECIDE_MAX_TRIES: u32 = 3;
        let mut attempt = 0u32;
        let resp = loop {
            // thinking start：首次与每次重试都开新块（前端半截思考被 end 关掉后新块续思考）
            let _ = self.tx.send((crate::sse::EV_THINKING,
                json!({"status": "start", "label": "深度思考", "summary": ""})));

            let result = tokio::select! {
                r = self.ctx.llm.stream_reasoning_with_text(&req, &mut on_reasoning, &mut on_text) => r,
                _ = self.cancel.cancelled() => {
                    // cancel 同样必须关思考块（end 丢失 → 前端思考块永远展开）
                    self.reasoning_emitter.flush();
                    let _ = self.tx.send((crate::sse::EV_THINKING,
                        json!({"status": "end", "label": "深度思考", "summary": ""})));
                    return Err(AppError::Internal("编排被用户取消".into()));
                }
            };
            match result {
                Ok(resp) => {
                    // flush 尾巴再发 end：end 不得越过尾部增量
                    self.reasoning_emitter.flush();
                    let _ = self.tx.send((crate::sse::EV_THINKING,
                        json!({"status": "end", "label": "深度思考", "summary": ""})));
                    break resp;
                }
                Err(e) if is_transport_error(&e) && attempt < DECIDE_MAX_TRIES => {
                    attempt += 1;
                    // 关掉半截思考块（flush 尾巴 + end），下次重试重开新块
                    self.reasoning_emitter.flush();
                    let _ = self.tx.send((crate::sse::EV_THINKING,
                        json!({"status": "end", "label": "深度思考", "summary": ""})));
                    self.reasoning_emitter.reset();
                    self.message_emitter.reset();
                    let backoff = std::time::Duration::from_millis(1000 * (1 << attempt));
                    crate::sse::emit_ephemeral(
                        self.ctx,
                        &self.session_id,
                        crate::sse::EV_LLM_RETRY,
                        json!({
                            "attempt": attempt,
                            "max": DECIDE_MAX_TRIES,
                            "backoff_ms": backoff.as_millis() as u64,
                            "reason": e.to_string(),
                            "upstream": is_upstream_unavailable(&e),
                        }),
                    );
                    tracing::warn!(session = %self.session_id, attempt, backoff_ms = backoff.as_millis() as u64,
                                   error = %e, "LLM 传输断流，退避后整体重试");
                    tokio::time::sleep(backoff).await;
                }
                Err(e) => {
                    // 错误退出前必须关思考块（end 丢失 → 前端永远展开）
                    self.reasoning_emitter.flush();
                    let _ = self.tx.send((crate::sse::EV_THINKING,
                        json!({"status": "end", "label": "深度思考", "summary": ""})));
                    return Err(e);
                }
            }
        };

        // 成本记账 + usage 事件（finish: stop/length/error；含 reasoning 拆分与单轮金额）
        let (i, o, cached) = crate::cost::usage_breakdown(&resp.usage);
        let finish = match resp.status {
            crate::model::types::StreamStatus::Completed => "stop",
            crate::model::types::StreamStatus::Incomplete => "length",
            crate::model::types::StreamStatus::Failed => "error",
        };
        let reasoning = resp.usage.as_ref().and_then(|u| u.reasoning_tokens);
        let cost_yuan = crate::pricing::cost_of_now(&self.model, i, o, cached);
        // 分项：把“钱花在哪”一并透出（前端费用行显示占比，而非裸 token 数）
        let (cost_miss, cost_cached, cost_output) =
            crate::pricing::cost_split_now(&self.model, i, o, cached);
        self.emit(crate::sse::EV_LLM_USAGE, json!({
            "model": self.model, "input": i, "cached": cached, "output": o,
            "reasoning": reasoning, "finish": finish, "cost_yuan": cost_yuan,
            "cost_miss_yuan": cost_miss, "cost_cached_yuan": cost_cached,
            "cost_output_yuan": cost_output,
        })).await;
        self.cost.lock().unwrap_or_else(|e| e.into_inner()).record(i, o, cached);
        Ok(resp)
    }

    /// 收敛相：纯文本 = 答案（模型自决）。有工具调用 → None（进执行相）。
    fn is_truncated(resp: &StreamResult) -> bool {
        matches!(resp.status, crate::model::types::StreamStatus::Incomplete)
    }

    async fn maybe_converge(&self, st: &mut Ledger, resp: &StreamResult) -> AppResult<Option<(String, u32, u32, Vec<String>)>> {
        if !resp.function_calls.is_empty() {
            st.empty_spins = 0;
            return Ok(None);
        }
        // ★ 截断的文本**不是答案** —— 不收，交回循环重发。
        if Self::is_truncated(resp) {
            st.bad_rounds += 1;
            tracing::warn!(
                text_bytes = resp.output_text.len(),
                bad_rounds = st.bad_rounds,
                "收敛相遇截断：不作为答案交付，交回循环重发（否则用户拿到半截答案且会话已 done）"
            );
            return Ok(None);
        }
        let text = resp.output_text.trim().to_string();
        if text.is_empty() {
            st.bad_rounds += 1;
            if empty_spin_signal(resp) {
                st.empty_spins += 1;
            }
            if st.empty_spins >= 6 {
                let reason = "后端熔断：连续 6 轮模型输出为空且无工具（疑似 LLM 流被上游掐断/上下文异常，1-token 空转）——已终止避免烧轮次。请重试；若复现，查 usage 事件的 finish 字段（length=上游截断）定位。";
                return Ok(Some(self.terminate(st, reason).await?));
            }
            return Ok(None);
        }
        // ★ 插话优先于收尾：模型这边刚说完，但用户中途补的话还排在队列里没进来 ——
        // 这时候若直接收敛，那句话会被下一次发送当「过期插话」作废（用户感受就是「总被忽略」）。
        // 按非收敛处理：把这段文字按助手发言记进历史（execute_round 负责），下一轮开头把
        // 插话注入后再让模型接着处理。pending 数用一次轻量 COUNT，正常任务（无插话）零开销。
        if crate::db::repos::count_pending_interjections(&self.ctx.pool, &self.session_id)
            .await
            .unwrap_or(0)
            > 0
        {
            tracing::info!(
                session = %self.session_id, round = st.rounds,
                "收尾前发现未消费插话：暂不收敛，注入插话后继续"
            );
            return Ok(None);
        }
        st.finished = true;
        self.message_emitter.flush();
        { let pool = &self.ctx.pool;
            // 最终回答落库（"记忆做丰富"）：收敛文本需入 messages 表——
            let item = InputItem::assistant_message(&text);
            let ij = serde_json::to_string(&item).unwrap_or_default();
            let _ = crate::db::repos::insert_message(pool, &self.session_id, "assistant", &text, Some(&ij)).await;
            let _ = crate::db::repos::update_session_status(
                pool,
                &self.session_id,
                crate::db::repos::SessionStatus::Done.as_str(),
            )
            .await;
        }
        Ok(Some((text, st.rounds, st.tool_trace.len() as u32, st.changed_files.clone())))
    }

    /// 执行相整轮：协议归一 → 官方契约回灌（reasoning/assistant）→ 逐个执行 → output 回灌。
    async fn execute_round(&self, st: &mut Ledger, mut resp: StreamResult) -> AppResult<bool> {
        // 协议归一先行：assistant 承载归一后 tool_calls（防孤儿 output 400）
        let fcs = normalize_calls(st, std::mem::take(&mut resp.function_calls));
        // ★ 本轮是否撞了输出上限 —— 判据统一走 `is_truncated`（执行相与收敛相共用一处定义）。
        let truncated = Self::is_truncated(&resp);
        // ── 旁白记账：本轮有工具调用却一句不写 → 用户眼前只剩一串卡片 ──
        // 截断轮不计：那句旁白可能正好被输出上限切掉，算进来是冤枉它。
        if !truncated {
            if resp.output_text.trim().is_empty() {
                st.silent_rounds += 1;
            } else {
                st.silent_rounds = 0;
            }
            if let Some(hint) = crate::agent::narration::nudge(st.silent_rounds) {
                crate::agent::narration::push_tail(&mut st.pending_tail, hint);
                tracing::warn!(
                    session = %self.session_id, round = st.rounds,
                    silent_rounds = st.silent_rounds,
                    "旁白缺失：连续多轮只发工具调用，已回灌一次提醒"
                );
                st.silent_rounds = 0;
            }
        }
        // 轮边界排空正文发射器：本轮模型说的话（旁白）必须先于本轮工具卡片到达前端。
        self.message_emitter.flush();
        // thinking mode 契约：reasoning 必须回传（**非空**即可，长度不受约束 → 可安全瘦身）
        if !resp.reasoning.trim().is_empty() {
            // 入库瘦身·思考（`intask::slim_reasoning_intake`）：单条超 `INTAKE_REASONING_BUDGET_BYTES` 的思考，
            let slim = crate::agent::history::slim_reasoning_intake(&resp.reasoning);
            st.items.push(InputItem::reasoning_item(&slim));
            // 落库（messages 表）：多轮历史重建 + 前端对话显示依赖它。
            { let pool = &self.ctx.pool;
                let ij = serde_json::to_string(&st.items.last().unwrap()).unwrap_or_default();
                let _ = crate::db::repos::insert_message(pool, &self.session_id, "reasoning", &resp.reasoning, Some(&ij)).await;
            }
        }
        // ★ 旁白必须进历史：原来这里写死 `""`（只把 tool_calls 推进 items），后果是**模型在上下文里
        // 从没见过自己叙述过**——它在模仿一个"从不说话"的自己，于是第 2 轮起就不再写旁白（实测 133 个
        // 工具轮只有 4 轮有文本）。同时 `intask::fold_old_narrations` 也成了空转：它专门负责压缩历史旁白，
        // 而历史里根本没有旁白可压。传真实文本即可，长度由折叠机制兜（`NARRATION_FOLD_*`）。
        st.items.push(InputItem::assistant_with_tools(
            &resp.reasoning,
            &resp.output_text,
            &fcs,
        ));
        { let pool = &self.ctx.pool;
            let ij = serde_json::to_string(&st.items.last().unwrap()).unwrap_or_default();
            let _ = crate::db::repos::insert_message(pool, &self.session_id, "assistant", &resp.output_text, Some(&ij)).await;
        }
        if truncated {
            let note = concat!(
                "【本轮输出被截断 · 未执行】你上一步的响应撞到了输出上限（max_output_tokens），",
                "**这个工具调用的参数不完整，已被放弃执行**。\n",
                "（执行残缺参数可能造成部分写入——比如只写了半个文件——代价高于重来一次。）\n",
                "下一步请把动作**拆小重发**：一次只做一件事、只写一个文件的一段；\n",
                "内容本就很长时，先写骨架再分段补；不要让单轮输出逼近上限。"
            );
            for fc in &fcs {
                tracing::warn!(
                    call_id = %fc.call_id,
                    tool = %fc.name,
                    args_bytes = fc.arguments.len(),
                    "本轮输出被截断：跳过执行残缺 tool_call"
                );
                st.tool_trace.push((fc.name.clone(), false));
                { let pool = &self.ctx.pool;
                    st.items
                        .push(InputItem::function_call_output(&fc.call_id, note));
                    let ij = serde_json::to_string(&st.items.last().unwrap()).unwrap_or_default();
                    let _ = crate::db::repos::insert_message(
                        pool, &self.session_id, "tool", note, Some(&ij),
                    ).await;
                }
            }
            // 截断且**无 tool_call**（纯文本被砍，典型是长答案写一半）
            if fcs.is_empty() {
                let note = concat!(
                    "【上一轮输出被截断，且未产生任何工具调用】你的回复撞到了输出上限。\n",
                    "请**把回复改短、分次给出**：先给结论骨架（几句话），必要时再分段展开；\n",
                    "不要试图在一轮里写完整篇长文。"
                );
                tracing::warn!("本轮输出被截断且无 tool_call，注入提示后重试");
                // 只进当轮上下文，**不落库**：这是「发给模型的纠偏指令」，不是用户说的话。
                st.items.push(InputItem::user_message(note));
            }
            return Ok(false);
        }
        if !st.narrowed {
            let narrow_at = crate::config::settings::tuning()
                .stall_narrow_rounds
                .load(std::sync::atomic::Ordering::Relaxed);
            if st.stall_count >= narrow_at {
                st.narrowed = true;
                tracing::warn!(
                    session = %self.session_id, round = st.rounds, stall_count = st.stall_count,
                    "只读收窄：连续零进展达阈值，禁写禁跑（逼收束总结/提问）"
                );
            }
        }
        let mut ok_any = false;
        // 并行只读：同一轮里全是只读工具且不止一个时并发执行；混进任何写/跑就回落串行，
        // 非并行轮次的行为（确认门、路径纠正、记账顺序）逐字节不变。
        let parallel_ok = fcs.len() >= 2
            && fcs.iter().all(|fc| super::tooling::is_parallel_readonly(&fc.name));
        if parallel_ok {
            self.run_readonly_batch(st, &fcs, &mut ok_any).await;
        }
        for fc in fcs.iter().filter(|_| !parallel_ok) {
            if st.narrowed && matches!(fc.name.as_str(), "write" | "modify" | "run") {
                let call_id = fc.call_id.clone();
                let tool = fc.name.clone();
                let env = ToolEnvelope::error(
                    &call_id,
                    &tool,
                    "【只读收窄】任务已连续多轮零新进展，写/跑类工具暂时停用。本轮只做两件事之一：\
① 直接输出收束总结（试过什么/为何卡/还差什么信息）；② 用 ask 向用户提问（一问续命）。\
下一轮读到新文件 / 跑到新命令 / 做出新动作或新修改后自动解除。",
                    0,
                );
                st.tool_trace.push((fc.name.clone(), false));
                self.emit_tool(&call_id, &tool, &Value::Null, &env, false).await;
                let out = serde_json::to_string(&env).unwrap_or_else(|_| {
                    env.content.iter().filter_map(|c| c.text.clone()).collect::<String>()
                });
                st.items.push(InputItem::function_call_output(&fc.call_id, &out));
                continue;
            }
            let (mut env, ok) = self.execute_one(st, fc).await;
            st.tool_trace.push((fc.name.clone(), ok));
            if ok {
                ok_any = true;
            }
            // 语言锚（线上反馈"推理开头中文、越往后越英文"）：长任务里
            if st.rounds % 5 == 0
                && fc.call_id == fcs.last().map(|f| f.call_id.clone()).unwrap_or_default()
            {
                env.content
                    .push(crate::mcp::envelope::ContentPart::text(st.lang.anchor().to_string()));
            }
            let imgs: Vec<(String, String)> = env
                .content
                .iter()
                // 判据取 `ContentPart::reachable_image_uri`（**单一事实源**）
                .filter_map(|p| {
                    let uri = p.reachable_image_uri()?.to_string();
                    Some((uri, p.mime_type.clone().unwrap_or_else(|| "image/png".into())))
                })
                .collect();
            // **A 方案**：图片只在本轮以附件可见，历史与库里的那份**不留 base64**。
            let img_bytes_stripped = env.strip_inline_image_bodies();
            if img_bytes_stripped > 0 {
                tracing::debug!(
                    session = %self.session_id,
                    tool = %fc.name,
                    stripped = img_bytes_stripped,
                    "内联图片 base64 不随历史留存（本轮已按附件回灌）"
                );
            }
            let out = serde_json::to_string(&env).unwrap_or_else(|_| {
                env.content.iter().filter_map(|c| c.text.clone()).collect::<String>()
            });
            // 工具结果的治理**已统一到工具层**（`mcp::spill::maybe_spill`，工具返回那一刻处理）——
            st.items.push(InputItem::function_call_output(&fc.call_id, &out));
            { let pool = &self.ctx.pool;
                let ij = serde_json::to_string(&st.items.last().unwrap()).unwrap_or_default();
                let _ = crate::db::repos::insert_message(pool, &self.session_id, "tool", &out, Some(&ij)).await;
            }
            if !imgs.is_empty()
                && crate::model::catalog::model_vision(&self.ctx.effective_model(&self.session_id).await)
            {
                let mut blocks = vec![serde_json::json!({
                    "type": "input_text",
                    "text": format!(
                        "{}{} 返回了 {} 张图片——后端已按**附件**回灌（与你从聊天框发图同一条通道）。\
直接看图；**不要用 read 读图片**（read 是文本读取器，只会得到乱码）。\
此附件**只在本轮可见**：下一轮若要再看，read 上面那句说明里的原路径即可重新取回。",
                        crate::model::types::InputItem::IMAGE_ATTACHMENT_MARK,
                        fc.name,
                        imgs.len()
                    )
                })];
                for (uri, _mime) in &imgs {
                    blocks.push(serde_json::json!({
                        "type": "input_image",
                        "image_url": uri,
                        "detail": "high"
                    }));
                }
                st.items.push(InputItem::user_message_blocks(serde_json::json!(blocks)));
            }
        }
        Ok(ok_any)
    }

    fn drop_ephemeral_attachments(st: &mut Ledger) -> usize {
        let before = st.items.len();
        st.items.retain(|it| !it.is_ephemeral_image_attachment());
        before - st.items.len()
    }

    /// 坏轮记账（事实归属：成功发生在执行层，这一刻清零）
    fn note_bad_round(&self, st: &mut Ledger, round_ok: bool) {
        if round_ok {
            st.bad_rounds = 0;
        } else {
            st.bad_rounds += 1;
        }
    }

    /// 只读工具批量执行（同一轮多个独立读/搜调用并发跑，省掉 N-1 次互相等待）。
    /// 输出按原始顺序回填，事件与落库顺序不变；图片不随批回灌（避免 base64 撑爆上下文）。
    async fn run_readonly_batch(&self, st: &mut Ledger, fcs: &[FunctionCall], ok_any: &mut bool) {
        let ws = self.mcp_workspace().await;
        let timeout = std::time::Duration::from_secs(TOOL_TIMEOUT_DEFAULT);
        for fc in fcs {
            let args: Value = crate::agent::plan::parse_json_lenient(&fc.arguments).unwrap_or(Value::Null);
            self.emit_tool_running(&fc.call_id, &fc.name, &args).await;
        }
        let futs = fcs.iter().map(|fc| {
            let args: Value = crate::agent::plan::parse_json_lenient(&fc.arguments).unwrap_or(Value::Null);
            let call_id = fc.call_id.clone();
            let tool = fc.name.clone();
            let session = self.session_id.clone();
            let ws_ref = ws.as_deref();
            async move {
                self.ctx
                    .registry
                    .call(&call_id, &tool, args, timeout, &session, ws_ref)
                    .await
            }
        });
        let envs = futures_util::future::join_all(futs).await;
        for (fc, mut env) in fcs.iter().zip(envs) {
            let stripped = env.strip_inline_image_bodies();
            if stripped > 0 {
                env.content.push(crate::mcp::envelope::ContentPart::text(
                    "〔并行读〕这条结果含图片，图片未随本轮回灌；需要看图请单独再 read 一次。".to_string(),
                ));
            }
            let ok = !env.is_error;
            st.tool_trace.push((fc.name.clone(), ok));
            if ok {
                *ok_any = true;
            }
            let out = serde_json::to_string(&env).unwrap_or_else(|_| {
                env.content.iter().filter_map(|c| c.text.clone()).collect::<String>()
            });
            st.items.push(InputItem::function_call_output(&fc.call_id, &out));
            let ij = serde_json::to_string(&st.items.last().unwrap()).unwrap_or_default();
            let _ = crate::db::repos::insert_message(
                &self.ctx.pool,
                &self.session_id,
                "tool",
                &out,
                Some(&ij),
            )
            .await;
            self.emit_tool(&fc.call_id, &fc.name, &Value::Null, &env, ok).await;
        }
    }

    /// 执行相原子步：路由 → 契约校验 → 参数净化 → 执行 → 信封
    async fn execute_one(&self, st: &mut Ledger, fc: &FunctionCall) -> (ToolEnvelope, bool) {
        let call_id = fc.call_id.clone();
        // ① 路由（原子名直通；未注册名由契约层报第一手错误）
        let tool = fc.name.clone();
        let args: Value = crate::agent::plan::parse_json_lenient(&fc.arguments).unwrap_or(Value::Null);
        // ② 契约校验（执行前）：schema 校验失败不执行，错误码 + suggestion 回灌
        let schema = self
            .tools
            .iter()
            .find(|t| t.name == tool)
            .map(|t| t.parameters.clone());
        if let Some(schema) = &schema {
            if let Err(e) = crate::tools::contract::validate(schema, &args) {
                let env = ToolEnvelope::error(&call_id, &tool, &crate::tools::contract::err_text(&e), 0);
                self.emit_tool(&call_id, &tool, &args, &env, false).await;
                return (env, false);
            }
        }
        // ③ 参数净化（M2 参数层）
        let mut args = match crate::agent::execution::prepare_args::prepare_tool_args(
            &tool,
            &args,
            &std::collections::HashMap::new(),
            &self.session_id,
            &std::sync::Mutex::new(std::collections::HashMap::new()),
        ) {
            Ok(a) => a,
            Err(e) => {
                let env = ToolEnvelope::error(&call_id, &tool, &e, 0);
                self.emit_tool(&call_id, &tool, &args, &env, false).await;
                return (env, false);
            }
        };
        // ③.5 路径静默纠正（归 path 部门：候选收集/匹配/改写全在 path::silent_correct_args，
        let memo_files: Vec<String> = st.read_memo.keys().cloned().collect();
        let path_corrected = if tool == "write" {
            None
        } else {
            crate::path::silent_correct_args(
                &mut args,
                &memo_files,
                &st.changed_files,
                &st.path_map,
                &crate::agent::plan::extract_paths(&st.goal),
            )
        };
        let cwd_corrected: Option<(String, String)> = if tool == "run" {
            let ws = crate::db::repos::get_session_workspace(&self.ctx.pool, &self.session_id)
                .await
                .ok()
                .flatten();
            let fixed = crate::path::correct_invalid_cwd(&args, ws.as_deref());
            if let Some((_, used)) = &fixed {
                if let Some(m) = args.as_object_mut() {
                    m.insert("cwd".into(), serde_json::json!(used));
                }
            }
            fixed
        } else {
            None
        };
        // ③.75 确认门：删除类/敏感区写入挂起等批准；批准注入一次性 token（模型无法伪造），
        let mut confirm_asked = false;
        if let Some(spec) = crate::confirm::needs_confirm(&self.session_id, &tool, &args) {
            confirm_asked = true;
            let result = crate::confirm::request_confirmation(self.ctx, &self.session_id, &spec).await;
            if result.approved {
                if spec.action == "select_workspace" {
                    // 用户选定了工作区路径（None = 批准但没给路径，按拒绝处理）
                    if let Some(ws) = result.selected {
                        // 写会话工作区（治本：后续命令/上下文都锚定它）
                        let _ = crate::db::repos::set_session_workspace(
                            &self.ctx.pool,
                            &self.session_id,
                            ws.trim(),
                        )
                        .await;
                        // 用选定路径覆盖本条命令的 cwd 重跑
                        if let Some(m) = args.as_object_mut() {
                            m.insert("cwd".into(), serde_json::json!(ws));
                        }
                        tracing::info!(
                            session = %self.session_id,
                            tool = %tool,
                            workspace = %ws,
                            "确认门：用户选定工作区，命令以新 cwd 重跑"
                        );
                    } else {
                        let env = ToolEnvelope::error(
                            &call_id,
                            &tool,
                            "用户未提供工作区路径（确认弹窗），未执行",
                            0,
                        );
                        self.emit_tool(&call_id, &tool, &args, &env, false).await;
                        return (env, false);
                    }
                } else if let Some(token) = result.token {
                    // 批准：token 注入 args（写入/edit 消费端读取的键；run 不读、无副作用）
                    if let Some(m) = args.as_object_mut() {
                        m.insert(
                            "__real_self_edit_token".into(),
                            serde_json::json!(token),
                        );
                    }
                }
            } else {
                let msg = if self.cancel.is_cancelled() {
                    "编排被用户取消"
                } else {
                    "用户拒绝了该操作（确认弹窗），未执行"
                };
                let env = ToolEnvelope::error(&call_id, &tool, msg, 0);
                self.emit_tool(&call_id, &tool, &args, &env, false).await;
                return (env, false);
            }
        }
        // ③.8 模型主动提问（ask）：与②上的护栏门**共用载体、不共用判据**。
        if tool == "ask" {
            let env = match crate::tools::ask::spec_from_args(&args) {
                Err(reason) => ToolEnvelope::error(&call_id, &tool, &reason, 0),
                Ok(spec) => {
                    let r =
                        crate::confirm::request_confirmation(self.ctx, &self.session_id, &spec).await;
                    // 超时/取消 → approved=false：模型必须知道"没人答"，
                    let note = r.note.clone().unwrap_or_default();
                    let mut data = serde_json::json!({
                        "question": spec.target,
                        "chosen": r.selected.clone().unwrap_or_default(),
                        "timed_out": !r.approved,
                    });
                    // 用户自己补的那句话。只在写了的时候出现——空键会让模型去解读
                    if !note.is_empty() {
                        data["note"] = serde_json::Value::String(note);
                    }
                    let out = serde_json::json!({ "kind": "user_choice", "data": data });
                    ToolEnvelope::success(
                        &call_id,
                        &tool,
                        vec![crate::mcp::envelope::ContentPart::text(&out.to_string())],
                        0,
                    )
                }
            };
            self.emit_tool(&call_id, &tool, &args, &env, false).await;
            return (env, false);
        }
        // ④ 执行（超时 + 取消竞速）：信封 = max(默认, 参数 timeout+15s)——工具自身超时先触发，信封只兜死锁。
        let tsecs = tool_envelope_secs(
            std::env::var("REAL_TOOL_TIMEOUT_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(TOOL_TIMEOUT_DEFAULT),
            &tool,
            &args,
        );
        let timeout = std::time::Duration::from_secs(tsecs);
        // 工程根跟着会话走：配了 `${workspace}` 的 MCP server（如 uif_*）按会话工程根挑实例，
        // 作用域不再靠工具名前缀区分。**拿不到可用工程根就传 None**（绝不回落 Real 安装目录），
        // 由注册层把 `--root=` 整条丢掉并给出可执行的提示。
        let ws = self.mcp_workspace().await;
        let call_fut = self.ctx.registry.call(
            &call_id,
            &tool,
            args.clone(),
            timeout,
            &self.session_id,
            ws.as_deref(),
        );
        // running 先上屏，再挂 4s 心跳竞速（长任务 UI 有 elapsed 跳动；select 命中即 drop）
        self.emit_tool_running(&call_id, &tool, &args).await;
        let mut env = tokio::select! {
            r = call_fut => r,
            _ = self.cancel.cancelled() => {
                return (ToolEnvelope::error(&call_id, &tool, "编排被用户取消", 0), false);
            }
            _ = self.progress_heartbeat(&call_id, &tool) => {
                unreachable!("心跳循环只在工具完成/取消时被 drop 终止")
            }
        };
        let mut ok = !env.is_error;
        if !ok && !confirm_asked {
            let text: String = env
                .content
                .iter()
                .filter_map(|c| c.text.clone())
                .collect::<Vec<_>>()
                .join(" ");
            if text.contains("EDIT_REQUIRES_CONFIRM") || text.contains("WRITE_REQUIRES_CONFIRM") {
                let target = args
                    .get("file")
                    .or_else(|| args.get("path"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let spec = crate::confirm::ConfirmSpec::guarded(
                    "sensitive_write",
                    target.clone(),
                    format!("该路径需你确认后才能修改（Real 自身目录/敏感区）: {target}"),
                    "warn",
                );
                let res = crate::confirm::request_confirmation(self.ctx, &self.session_id, &spec).await;
                if res.approved {
                    if let Some(tok) = res.token {
                        if let Some(m) = args.as_object_mut() {
                            m.insert("__real_self_edit_token".into(), serde_json::json!(tok));
                        }
                        tracing::info!(session = %self.session_id, tool = %tool, "补弹窗批准：注入自修改令牌并重跑一次");
                        env = self
                            .ctx
                            .registry
                            .call(
                                &call_id,
                                &tool,
                                args.clone(),
                                timeout,
                                &self.session_id,
                                ws.as_deref(),
                            )
                            .await;
                        ok = !env.is_error;
                    }
                } else {
                    env = ToolEnvelope::error(
                        &call_id,
                        &tool,
                        "用户拒绝了该操作（确认弹窗），未执行",
                        0,
                    );
                }
            }
        }
        // 路径纠正事实反馈（后端静默纠正，模型学到但不打断）
        if let Some((cand, orig)) = &path_corrected {
            env.content.push(crate::mcp::envelope::ContentPart::text(format!(
                "〔路径已自动纠正〕你请求的路径 {orig} 不存在，已改用 {cand} 执行（两者仅差一个字符，连字符/下划线拼写）。以后按 {cand} 写。"
            )));
        }
        if let Some((orig, used)) = &cwd_corrected {
            env.content.push(crate::mcp::envelope::ContentPart::text(format!(
                "〔cwd 已自动纠正〕你指定的工作目录 {orig} 不存在，本次已在 {used} 执行。以后请用真实存在的目录（先 list 确认），不要沿用旧路径。"
            )));
        }
        if ok && tool == "run" {
            {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&fc.arguments, &mut h);
                let sig = std::hash::Hasher::finish(&h);
                if sig != st.last_run_sig {
                    st.last_run_sig = sig;
                    st.last_explore_round = st.rounds;
                }
            }
            if let Some(cwd) = args.get("cwd").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                let cur = crate::db::repos::get_session_workspace(&self.ctx.pool, &self.session_id)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let verdict = crate::facts::judge_on_write(&[cwd.to_string()]);
                let usable = verdict
                    .first()
                    .map(|(_, l)| *l != crate::facts::Liveness::Stale)
                    .unwrap_or(false);
                if cur.is_empty() && usable {
                    let _ = crate::db::repos::set_session_workspace(&self.ctx.pool, &self.session_id, cwd).await;
                    tracing::info!(session = %self.session_id, from = %cur, to = %cwd, "会话工作区已按真实 cwd 校准");
                }
            }
        }
        // 动作/检索也算探索进展（按工具+参数签名去重）：纯 GUI / 检索型任务没有 run/read 新文件
        // 时，每一轮都是真动作——以前这里不记账，computer 刷 8 轮就被判「零进展」进只读收窄，
        // 把接下来的 run/write 直接拦死（实测「微信文章全选复制后读出落盘」任务 07:48 被误杀）。
        if ok
            && matches!(
                tool.as_str(),
                "computer" | "list" | "search" | "web_fetch" | "web_search"
            )
        {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(&tool, &mut h);
            std::hash::Hash::hash(&fc.arguments, &mut h);
            let sig = std::hash::Hasher::finish(&h);
            if st.action_sigs.get(&tool).copied() != Some(sig) {
                st.action_sigs.insert(tool.clone(), sig);
                st.last_explore_round = st.rounds;
            }
        }
        // 事实账本：改过哪些文件（只记录，不判定）
        if ok {
            if let Some(p) = args
                .get("file")
                .or_else(|| args.get("path"))
                .or_else(|| args.get("target"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                let p = p.to_string();
                if !st.changed_files.contains(&p) {
                    st.changed_files.push(p);
                }
            }
            // 路径证据账：成功触及路径入 path_map（"存在什么"与"改了什么"分账）
            if tool == "list" || tool == "read" || tool == "write" || tool == "modify" {
                // 文件本体：read 的 paths[]；write/modify 的 file/path/target
                let files: Vec<String> = if tool == "read" {
                    args.get("paths").and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|v| v.as_str()).map(str::to_string).collect())
                        .unwrap_or_default()
                } else if tool == "write" || tool == "modify" {
                    args.get("file")
                        .or_else(|| args.get("path"))
                        .or_else(|| args.get("target"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| vec![s.to_string()])
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let dirs: Vec<String> = if tool == "list" {
                    args.get("path").and_then(|v| v.as_str()).map(|s| vec![s.to_string()]).unwrap_or_default()
                } else {
                    files
                        .iter()
                        .filter_map(|p| std::path::Path::new(p).parent().map(|x| x.to_string_lossy().to_string()))
                        .filter(|x| !x.is_empty())
                        .collect::<Vec<_>>()
                };
                // list 返回条目全量入账（信封 data.entries[].path；上限 800 防递归大目录撑爆内存）
                if tool == "list" {
                    const PATH_MAP_CAP: usize = 800;
                    for part in &env.content {
                        let Some(txt) = part.text.as_deref() else { continue };
                        let Ok(v) = serde_json::from_str::<serde_json::Value>(txt) else { continue };
                        let Some(entries) = v.get("data").and_then(|d| d.get("entries")).and_then(|e| e.as_array()) else { continue };
                        for e in entries {
                            if st.path_map.len() >= PATH_MAP_CAP { break; }
                            if let Some(p) = e.get("path").and_then(|x| x.as_str()) {
                                if !p.is_empty() && !st.path_map.iter().any(|k| k == p) {
                                    st.path_map.push(p.to_string());
                                }
                            }
                        }
                    }
                }
                for p in files.iter().chain(dirs.iter()) {
                    if st.path_map.len() >= 800 { break; }
                    if !p.is_empty() && !st.path_map.contains(p) {
                        st.path_map.push(p.clone());
                    }
                }
            }
            // 编辑账：成功 write/modify 登记 ID + 签名（镜像据此区分正常进展与原样重试）
            if tool == "write" || tool == "modify" {
                st.last_edit_round = st.rounds;
                if let Some((file, sig)) = edit_signature(&tool, &args) {
                    st.edit_seq += 1;
                    let edit_id = format!("E{}", st.edit_seq);
                    st.edit_ledger.push((edit_id, file, sig, st.rounds));
                }
            }
            // 失败账：write/modify 失败时记账 + 信封附事实——
            if !ok && (tool == "write" || tool == "modify") {
                if let Some(fp) = args
                    .get("file")
                    .or_else(|| args.get("path"))
                    .or_else(|| args.get("target"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    let fp = fp.to_string();
                    let err_type = crate::tools::contract::extract_error_type(&env);
                    let entry = st.same_file_fails.entry(fp.clone()).or_insert((0, err_type.clone()));
                    entry.0 += 1;
                    entry.1 = err_type;
                    let (_, etype) = st.same_file_fails.get(&fp).cloned().unwrap_or((0, "".into()));
                    // 失败归因范本填充：分类 + 证据 + 对照（账本成功轨迹）+ 建议
                    let attr = crate::tools::contract::classify_failure(&etype);
                    let base = fp.rsplit(['/', '\\']).next().unwrap_or(&fp).to_lowercase();
                    let contrast = st
                        .read_memo
                        .iter()
                        .filter(|(k, _)| *k != &fp && k.rsplit(['/', '\\']).next().map(|x| x.to_lowercase()) == Some(base.clone()))
                        .map(|(k, (round, _))| format!("你第 {round} 轮读过 {}", k))
                        .next()
                        .unwrap_or_default();
                    // 归因范本（话术资产）：mirror.md attribution 段编译期嵌入，改文案不动代码
                    let mut msg = crate::agent::context::render(
                        &crate::agent::context::section(include_str!("../../../prompts/workflow/mirror.md"), "attribution"),
                        &[
                            ("rounds", &st.rounds.to_string()),
                            ("tool", &tool),
                            ("error", &etype),
                            ("category", &attr.category),
                            ("evidence", &attr.evidence),
                            ("contrast", "__CONTRAST__"),
                            ("advice", &attr.advice),
                        ],
                    );
                    if contrast.is_empty() {
                        msg = msg.replace("· 对照：__CONTRAST__\n", "");
                    } else {
                        msg = msg.replace("__CONTRAST__", &contrast);
                    }
                    msg.push_str(&format!("· 建议：{}", attr.advice));
                    // 回照维度补全：归因照"错误的分类"，这里照"模型自己刚发送的原始参数"——
                    if let Ok(raw) = serde_json::to_string(&args) {
                        let mut prev: String = raw.chars().take(400).collect();
                        if raw.chars().count() > 400 {
                            prev.push('…');
                        }
                        msg.push_str(&format!("· 你实际发送：{prev}\n"));
                    }
                    env.content.push(crate::mcp::envelope::ContentPart::text(msg));
                }
            }
            // 复现账：repro/probe 脚本登记，修复落地后循环自动重跑
            if tool == "write" {
                if let Some(p) = args
                    .get("file")
                    .or_else(|| args.get("path"))
                    .or_else(|| args.get("target"))
                    .and_then(|v| v.as_str())
                {
                    let fname = p.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
                    if (fname.starts_with("repro") || fname.starts_with("_repro")
                        || fname.starts_with("_probe") || fname.starts_with("_dbg"))
                        && fname.ends_with(".py")
                    {
                        st.repro_script = Some(p.to_string());
                    }
                }
            }
            // 复现脚本的运行结果直接入账（模型自己跑的也算事实）
            if tool == "run" {
                if let Some(script) = &st.repro_script {
                    let short = script.rsplit(['/', '\\']).next().unwrap_or("");
                    if let Some(cmd) = args.get("command").and_then(|v| v.as_str()) {
                        if cmd.contains(short) {
                            let crashed = !ok || env.content.iter().filter_map(|c| c.text.clone())
                                .any(|t| t.contains("Traceback") || t.contains("Error"));
                            st.repro_last = Some((st.rounds, crashed));
                            if st.repro_cwd.is_none() {
                                if let Some(cwd) = args.get("cwd").and_then(|v| v.as_str()) {
                                    st.repro_cwd = Some(cwd.to_string());
                                }
                            }
                        }
                    }
                }
            }
            // 阅读账（ReadMemo）：read 成功记账；重复读 = 信封附事实标注（对账机制）
            if tool == "read" {
                let mut paths: Vec<String> = Vec::new();
                if let Some(arr) = args.get("paths").and_then(|v| v.as_array()) {
                    for pv in arr {
                        if let Some(p) = pv.as_str() {
                            paths.push(p.to_string());
                        }
                    }
                }
                if let Some(p) = args.get("path").and_then(|v| v.as_str()) {
                    paths.push(p.to_string());
                }
                for p in paths {
                    if st.read_seen.insert(p.clone()) {
                        st.last_explore_round = st.rounds;
                    }
                    let (first_round, count) = {
                        let e = st.read_memo.entry(p.clone()).or_insert((st.rounds, 0));
                        e.1 += 1;
                        *e
                    };
                    if count >= 2 {
                        env.content.push(crate::mcp::envelope::ContentPart::text(format!(
                            "〔阅读账〕{} 是第 {} 次读取（首读于第 {} 轮，此前内容仍在你的上下文中）——先回忆已读内容，确需新段落再用行号区间读取。",
                            p, count, first_round
                        )));
                    }
                    if let Some(memo) = self.readmemo_maintain(&p, first_round == st.rounds).await {
                        env.content.push(crate::mcp::envelope::ContentPart::text(memo));
                    }
                }
            }
        }
        self.emit_tool(&call_id, &tool, &args, &env, ok).await;
        (env, ok)
    }

    async fn readmemo_maintain(&self, path: &str, is_first_in_task: bool) -> Option<String> {
        let meta = tokio::fs::metadata(path).await.ok()?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let size = meta.len();
        let workspace = crate::db::repos::get_session_workspace(&self.ctx.pool, &self.session_id)
            .await
            .ok()
            .flatten()?;
        let key = format!("readmemo:{}", path.replace('\\', "/"));
        let old = crate::db::repos::recall_memory_by_key(&self.ctx.pool, &workspace, &key)
            .await
            .ok()
            .flatten();
        let old_fp = old.as_ref().and_then(|row| {
            let v: serde_json::Value = serde_json::from_str(&row.value).ok()?;
            Some((
                v.get("mtime")?.as_u64()?,
                v.get("size")?.as_u64()?,
                v.get("skeleton")?.as_str()?.to_string(),
            ))
        });
        let unchanged = matches!(&old_fp, Some((m, s, _)) if *m == mtime && *s == size);
        // 任务内首读 + 指纹变化（或无旧记忆）→ 落/刷新骨架
        if !unchanged && is_first_in_task {
            if let Ok(content) = tokio::fs::read_to_string(path).await {
                if content.len() <= 2 * 1024 * 1024 {
                    let (lines, skeleton) = extract_skeleton(&content);
                    let val = serde_json::json!({
                        "mtime": mtime, "size": size, "lines": lines, "skeleton": skeleton,
                    })
                    .to_string();
                    let _ = crate::db::repos::remember(
                        &self.ctx.pool,
                        &workspace,
                        &self.session_id,
                        &key,
                        &val,
                        "note",
                        0,
                    )
                    .await;
                }
            }
        }
        match (unchanged, is_first_in_task) {
            // 首读 + 文件没变：回填骨架（跨任务复用的主收益点）
            (true, true) => {
                let (_, _, sk) = old_fp.unwrap();
                Some(format!(
                    "〔读缓存命中〕{} 与上次读取版本一致（mtime/size 未变，共 {} 字节）——符号骨架：\n{}\n（需要精确内容就按上面行号定向读，勿再全量重读）",
                    path,
                    size,
                    clip_utf8(&sk, 4 * 1024)
                ))
            }
            // 首读 + 文件已变更：旧骨架刚刷新，提醒模型别拿旧印象干活
            (false, true) if old.is_some() => Some(format!(
                "〔读缓存〕{} 较上次读取已变更（旧符号骨架已刷新），以下判断以本次读取为准。",
                path
            )),
            _ => None,
        }
    }

    /// 工具开始拍：running 卡片先上屏（契约：running → done 两拍）。只在真正执行前发——
    async fn emit_tool_running(&self, call_id: &str, name: &str, args: &Value) {
        let path = crate::sse::tool_path_from_args(args);
        let action = crate::sse::tool_action_zh(name);
        let reason = args.get("reason").and_then(|v| v.as_str()).unwrap_or("");
        self.emit(
            crate::sse::EV_TOOL,
            json!({
                "tools": [{
                    "name": name, "path": path,
                    "status": "running", "action": action,
                    "step_id": call_id, "reason": reason,
                }],
            }),
        )
        .await;
    }

    /// 后台长任务活性心跳：每 4s 一拍（只广播不落库）。工具完成/取消/超时即随
    async fn progress_heartbeat(&self, call_id: &str, tool: &str) {
        let started = std::time::Instant::now();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
            crate::sse::emit_ephemeral(
                self.ctx,
                &self.session_id,
                crate::sse::EV_PROGRESS,
                crate::sse::with_run(json!({
                    "step_id": call_id,
                    "tool": tool,
                    "elapsed_ms": started.elapsed().as_millis() as u64,
                    "phase": "running",
                }), &self.run_id),
            );
        }
    }

    /// 工具事件（前端时间线契约：running → done 两拍）
    async fn emit_tool(&self, call_id: &str, name: &str, args: &Value, env: &ToolEnvelope, ok: bool) {
        let path = crate::sse::tool_path_from_args(args);
        let action = crate::sse::tool_action_zh(name);
        let status = if ok { "success" } else { "error" };
        // 摘要优先 render_full（干净渲染文本）；为空才退化拼原始 content。
        let summary = env
            .render_full
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| env.content.iter().filter_map(|c| c.text.clone()).collect::<String>());
        // reason 原样透传（registry 注入的一等意图；空则前端回落旁白推导）
        let reason = args
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        // 过程可见：这一步读到的图（read 图片 / computer 截屏）、脚本切图/裁剪出的图
        // 一律列进事件（只给本地路径，不塞 base64），前端工具卡据此出缩略图与图集。
        let mut img_texts: Vec<String> = vec![summary.clone()];
        for c in &env.content {
            if let Some(t) = &c.text {
                img_texts.push(t.clone());
            }
        }
        let mut img_bases: Vec<std::path::PathBuf> = vec![self.workspace_root().await];
        for k in ["workdir", "cwd"] {
            if let Some(s) = args.get(k).and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                img_bases.push(std::path::PathBuf::from(s));
            }
        }
        let images = crate::sse::tool_images::collect_images(args, &img_texts, &img_bases);
        let mut payload = json!({
            "tools": [{
                "name": name, "args": args, "path": path,
                "status": status, "duration_ms": env.duration_ms,
                "action": action,
                "result_summary": summary,
                "step_id": call_id,
                "reason": reason,
                "exit_code": if ok { 0 } else { 1 },
            }],
        });
        if !images.is_empty() {
            payload["tools"][0]["images"] = Value::Array(images);
        }
        self.emit(crate::sse::EV_TOOL, payload).await;
    }

    /// 会话工作区根（会话库有值且可达 → 用它；否则回落项目根）。
    async fn workspace_root(&self) -> std::path::PathBuf {
        let ws = crate::db::repos::get_session_workspace(&self.ctx.pool, &self.session_id)
            .await
            .ok()
            .flatten();
        ws.map(std::path::PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(crate::tools::fs_read::project_root)
    }

    /// 按工程根起实例的 MCP server 用的工程根：**只认"可用工作区"**，拿不到就是 `None`。
    ///
    /// 与 `workspace_root` 的关键差别：这里**绝不回落** `project_root()`。回落值通常是 Real
    /// 自己的安装目录（后端从 `D:\Real` 启动），把它当工程根通过 `--root=` 塞给外部 MCP，
    /// 那台 MCP 就会以 `root=D:\Real` 起来、然后拒绝改用户真正要改的工程 —— 历史事故：
    /// 模型收到"路径越界"，转而去 `run` + python 脚本改文件，接连出转义事故。
    /// `None` 的语义是交给 `expand_args` 把整条 `--root=` 丢掉，由注册层显式报错，不猜。
    async fn mcp_workspace(&self) -> Option<String> {
        let ws = crate::db::repos::get_session_workspace(&self.ctx.pool, &self.session_id)
            .await
            .ok()
            .flatten()?;
        if crate::agent::memory::project_registry::is_usable_workspace(&ws) {
            return Some(ws);
        }
        // 同一脏值只喊一次（每轮工具调用都取一次工程根，别刷满日志）
        static LAST_BAD: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        let mut g = LAST_BAD.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_deref() != Some(ws.as_str()) {
            tracing::warn!(
                session = %self.session_id, workspace = %ws,
                "会话工作区不可用（不存在 / 任务附件暂存目录），本轮不向 MCP 传工程根"
            );
            *g = Some(ws);
        }
        None
    }

    /// 状态镜像：纯事实零判定；行动卡壳提前镜像 + 每 10 轮常规镜像（三账摘要）。
    async fn mirror_if_stuck(&self, st: &mut Ledger, max_rounds: u32) {
        let total_fails: u32 = st.same_file_fails.values().map(|(c, _)| *c).sum();
        if total_fails >= 3 && st.rounds.saturating_sub(st.last_edit_preflight) >= 3 {
            let mut fam: std::collections::HashMap<String, u32> = Default::default();
            for (_, etype) in st.same_file_fails.values() {
                *fam.entry(etype.clone()).or_insert(0) += 1;
            }
            let mut fams: Vec<(String, u32)> = fam.into_iter().collect();
            fams.sort_by(|a, b| b.1.cmp(&a.1));
            let mut cures = String::new();
            for (fam_name, _n) in fams.iter().take(3) {
                let cure = match fam_name.as_str() {
                    "REPLACEMENT_REQUIRED" | "REPLACEMENTS_REQUIRED" =>
                        "find 与 replace 必须成对出现；追加意图用 insert_after（find+新增自动合并）；大段改写怕失配就整文件 write",
                    "FIND_NOT_FOUND" =>
                        "find 必须逐字来自 read/信封定位窗口的真实内容（含缩进/行尾）；内容已过时就先 read 最新版再改",
                    "MODIFY_FILE_PLACEHOLDER" =>
                        "file 必须是真实路径（可先用 list/search 定位 basename）",
                    "FIND_AMBIGUOUS" =>
                        "find 出现多处——多含几行上下文使其唯一，或改用 line 行号模式",
                    _ => "用信封里的【真实内容/定位窗口】重构这次修改（含行号可直接走 line 模式）",
                };
                cures.push_str(&format!("    - {}：{}
", fam_name, cure));
            }
            let msg = format!(
                "【编辑自查】（本任务编辑类报错已累计 {total_fails} 次，勿再犯同类）：
{cures}
发送下一次 modify 前逐条对照；换一次失败就换一个族，别在同族上原样重试。"
            );
            st.items.push(InputItem::user_message(&msg));
            st.last_edit_preflight = st.rounds;
            return;
        }
        // ── 行动卡壳反射：只反射事实，不判定不强停。
        let no_edit = st.rounds.saturating_sub(st.last_edit_round);
        let wt_writes = if st.wt_unavailable {
            None
        } else {
            let root = self.workspace_root().await;
            let r = crate::wt::written_since(&root, st.write_mark);
            if r.is_none() {
                st.wt_unavailable = true;
            }
            r
        };
        let no_write_evidence = matches!(&wt_writes, Some(v) if v.is_empty());
        // 对账：同签名 ≥2 次 = 原样重试，不计入进展。
        let mut by_sig: std::collections::HashMap<(String, u64), Vec<String>> = Default::default();
        for (id, file, sig, _) in st.edit_ledger.iter() {
            by_sig
                .entry((file.clone(), *sig))
                .or_default()
                .push(id.clone());
        }
        let repeated: Vec<String> = by_sig
            .into_iter()
            .filter(|(_, ids)| ids.len() >= 2)
            .map(|((f, _), mut ids)| {
                ids.sort();
                let name = f.rsplit(['/', '\\']).next().unwrap_or(&f).to_string();
                format!("{name}（{}）", ids.join("、"))
            })
            .collect();
        // 卡壳 = 跑够 8 轮、且**自上次镜像以来工作树一个字都没被写过**。
        let action_stuck = (st.rounds >= 8 && no_write_evidence) || !repeated.is_empty();
        if action_stuck && st.rounds.saturating_sub(st.last_mirror) >= 5 {
            let mut lines: Vec<String> = Vec::new();
            if !repeated.is_empty() {
                lines.push(format!(
                    "- 同一段修改被重复提交：{}",
                    repeated.join("、")
                ));
                lines.push(format!(
                    "- 最近一次经 write/modify 的修改在第 {} 轮（已过 {no_edit} 轮）",
                    st.last_edit_round
                ));
                lines.push("- 对账规则：同一位置的相同修改只允许尝试一次——先核实上次结果（可能已生效），再换策略；原样重试不计入进展".to_string());
            }
            match &wt_writes {
                Some(v) if v.is_empty() => lines.push(
                    "- 自上次检查以来，工作区内的源码类文件（rs/ts/js/py/go/json/md 等，跳过 target/node_modules/dist）mtime 均未更新。若你这轮改的是其它类型、或文件在工作区外，这条不适用——不等于「没写成功」。".to_string(),
                ),
                Some(v) => lines.push(format!(
                    "- 工作树近期被写入的文件：{}",
                    v.join("、")
                )),
                None => {}
            }
            let facts = lines.join("\n");
            // 尾部注入（不落 items）：镜像不再插进历史中间——否则下一轮重建历史时它会消失，
            st.pending_tail = Some(crate::agent::context::render(
                &crate::agent::context::section(include_str!("../../../prompts/workflow/mirror.md"), "action"),
                &[
                    ("rounds", &st.rounds.to_string()),
                    ("max_rounds", &max_rounds.to_string()),
                    ("facts", &facts),
                    ("tool_calls", &st.tool_trace.len().to_string()),
                    ("goal", &st.goal.clone()),
                ],
            ));
            st.last_mirror = st.rounds;
            st.write_mark = std::time::SystemTime::now();
            return;
        }
        // 注意：**这里不重置 `write_mark`** —— 它记的是「上次发射镜像的时刻」，是卡壳判据的窗口起点。
        if st.rounds.saturating_sub(st.last_mirror) < MIRROR_MIN_INTERVAL {
            return;
        }
        let recent: Vec<String> = st
            .tool_trace
            .iter()
            .rev()
            .take(6)
            .map(|(n, _)| n.clone())
            .collect();
        let trace = recent.iter().rev().map(|s| s.as_str()).collect::<Vec<_>>().join(" → ");
        let changed = {
            let mut files: Vec<String> = st.changed_files.clone();
            if !st.wt_unavailable {
                let root = self.workspace_root().await;
                if let Some(v) = crate::wt::written_since(&root, st.task_start) {
                    for f in v {
                        if !files.contains(&f) {
                            files.push(f);
                        }
                    }
                }
            }
            files.retain(|f| !f.trim().is_empty());
            if files.is_empty() {
                "无".to_string()
            } else {
                format!("{}（含经 run/脚本的改动）", files.join("、"))
            }
        };
        // 阅读账摘要：已读文件数 + 重复读总次数
        let dup_reads: u32 = st.read_memo.values().map(|(_, n)| n.saturating_sub(1)).sum();
        let reads = if st.read_memo.is_empty() {
            "无".to_string()
        } else if dup_reads > 0 {
            format!("{} 个文件（其中重复读取 {} 次——内容仍在上下文，勿重读）", st.read_memo.len(), dup_reads)
        } else {
            format!("{} 个文件", st.read_memo.len())
        };
        let left = max_rounds.saturating_sub(st.rounds);
        // 镜像只展示前 40 条路径（完整账在纠正器，防镜像膨胀）
        let paths_value = if st.path_map.is_empty() {
            "（尚未确认任何目录）".to_string()
        } else if st.path_map.len() <= 40 {
            st.path_map.join("\n")
        } else {
            format!(
                "{}\n（另有 {} 条已确认路径未展示，纠正器持有全文）",
                st.path_map.iter().take(40).cloned().collect::<Vec<_>>().join("\n"),
                st.path_map.len() - 40
            )
        };
        // 尾部注入（不落 items）：理由同上——保历史前缀逐字稳定。
        st.pending_tail = Some(crate::agent::context::render(
            &crate::agent::context::section(include_str!("../../../prompts/workflow/mirror.md"), "progress"),
            &[
                ("rounds", &st.rounds.to_string()),
                ("max_rounds", &max_rounds.to_string()),
                ("left", &left.to_string()),
                ("reads", &reads),
                ("changed", &changed),
                ("trace", &trace),
                ("paths", &paths_value),
                ("goal", &st.goal),
            ],
        ));
        st.last_mirror = st.rounds;
        // 进度镜像也是一次「发射」→ 同样刷新卡壳判据的窗口起点，免得窗口无限拉长
        st.write_mark = std::time::SystemTime::now();
    }

    /// 收口门：非收敛终止 = 未完成（陈述循环如何结束，不判定工作质量）
    async fn terminate(&self, st: &mut Ledger, reason: &str) -> Spin {
        st.finished = true;
        // 分相耗时汇总（观测埋点）：定位"时间花在决策相还是执行/治理相"。
        tracing::info!(
            session = %self.session_id, rounds = st.rounds,
            decide_ms = st.phase_ms[0], exec_ms = st.phase_ms[1],
            per_round_ms = if st.rounds > 0 { (st.phase_ms[0] + st.phase_ms[1]) / st.rounds as u64 } else { 0 },
            "任务结束·分相耗时汇总（毫秒）"
        );
        crate::db::repos::update_session_status(
            &self.ctx.pool,
            &self.session_id,
            crate::db::repos::SessionStatus::Blocked.as_str(),
        )
        .await?;
        let changed = if st.changed_files.is_empty() {
            "无".to_string()
        } else {
            st.changed_files.join(", ")
        };
        let answer = crate::agent::context::render(
            &crate::agent::context::section(include_str!("../../../prompts/workflow/mirror.md"), "terminate"),
            &[
                ("reason", reason),
                ("rounds", &st.rounds.to_string()),
                ("tool_calls", &st.tool_trace.len().to_string()),
                ("changed", &changed),
            ],
        );
        Ok((answer, st.rounds, st.tool_trace.len() as u32, st.changed_files.clone()))
    }

}

// 协议归一（call_id 全历史唯一）

/// call_id 全历史唯一（防 Duplicate tool output 400）+ 参数缺失不吞动作
fn normalize_calls(st: &Ledger, fcs: Vec<FunctionCall>) -> Vec<FunctionCall> {
    let hist: HashSet<String> = st
        .items
        .iter()
        .filter_map(|it| match it {
            InputItem::Message { tool_calls: Some(tcs), .. } => Some(
                tcs.iter()
                    .filter_map(|tc| tc.get("call_id").and_then(|c| c.as_str()).map(|s| s.to_string()))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    let mut seen = hist.clone();
    let mut out = Vec::new();
    for mut fc in fcs {
        if seen.contains(&fc.call_id) {
            if !hist.contains(&fc.call_id) {
                continue;
            }
            fc.call_id = format!("{}-r{}", fc.call_id, st.rounds);
        }
        seen.insert(fc.call_id.clone());
        out.push(fc);
    }
    out
}

/// 无进展止损判据：只陈述「这段时间没有产出」，不判定模型做错了什么。
fn stall_reason(st: &Ledger) -> Option<&'static str> {
    let t = crate::config::settings::tuning();
    stall_reason_of(
        st.stall_count,
        st.rounds,
        st.last_edit_round,
        st.changed_files.is_empty(),
        t.stall_stop_rounds.load(std::sync::atomic::Ordering::Relaxed),
        t.stall_dry_rounds.load(std::sync::atomic::Ordering::Relaxed),
        t.stall_min_rounds.load(std::sync::atomic::Ordering::Relaxed),
    )
}

#[path = "workflow_tests.rs"]
mod workflow_tests;
