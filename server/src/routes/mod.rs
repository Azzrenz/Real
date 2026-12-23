//! 路由装配

pub mod agents;
pub mod auth;
pub mod auth_guard;
pub mod chat;
pub mod cognition;
pub mod screenshot;
pub mod experience;
pub mod feedback;
pub mod project_rules;
pub mod growth;
pub mod health;
pub mod mcp;
pub mod memory;
pub mod origin_guard;
pub mod real_guard;
pub mod reveal;
pub mod rooms;
pub mod schedule;
pub mod self_improve;
pub mod sessions;
pub mod settings;
pub mod skills;
pub mod web;
pub mod workspace;

use crate::state::AppState;
use axum::extract::DefaultBodyLimit;
use axum::http::{header, Method};
use axum::routing::{delete, get, post};
use axum::Router;
use tower_http::cors::{AllowOrigin, CorsLayer};

/// 装配路由并落到具体状态（`with_state`）：层序是本函数的一部分，必须能被一眼看全，
/// 故 `state` 作为参数传入、在这里统一收口（鉴权层需要投影 `AppState`）。
pub fn router(state: AppState) -> Router {
    // CORS：来源按 origin_guard 白名单判定，方法/头收窄到实际使用集合。
    // `allow_credentials(true)`：手机端走 HttpOnly Cookie 鉴权，跨源时必须允许带凭据。
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(
            |origin: &axum::http::HeaderValue, _parts| {
                origin_guard::is_allowed_origin(origin.to_str().ok())
            },
        ))
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION, header::ACCEPT]);

    let web_root = web::startup_web_root();

    let app = Router::new()
        .route("/health", get(health::health))
        .route("/ready", get(health::ready))
        .route("/api/sessions", get(sessions::list).post(sessions::create))
        .route("/api/feedback", post(feedback::rate))
        .route(
            "/api/sessions/{id}",
            get(sessions::get)
                .patch(sessions::update)
                .delete(sessions::delete),
        )
        // ⚠️ 附件（图片/文档）以 base64 内联在 JSON 里，体积天然是原文件的约 1.37 倍，
        // 而 axum 默认的 `DefaultBodyLimit` 只有 2MB —— 结果是**超过约 1.4MB 的原图
        // 在进入 handler 之前就被 413 挡掉**（`Failed to buffer the request body`），
        // 业务侧连一条日志都不会有，表现为「附件发不出去」。
        // 前端单文件上限 8MB（`attachments.ts: MAX_FILE_BYTES`）⇒ base64 ≈10.7MB，
        // 取 16MB 留出 JSON 包装与多附件的余量。**只放开这一条路由**，其余接口维持默认。
        .route(
            "/api/sessions/{id}/chat",
            post(chat::chat).layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/api/sessions/{id}/interject", post(sessions::interject))
        .route("/api/sessions/{id}/interjections", get(sessions::interjections))
        // 协作层（P2）：房间成员（谁在房里）与看板（谁先说话由 speaker.rs 算）
        .route("/api/sessions/{id}/participants", get(rooms::list).post(rooms::add))
        .route("/api/sessions/{id}/participants/{agent_id}", delete(rooms::remove))
        // 工作台层（P1）：一次聚合取全（今日/看板/账本/历史），另有看板拖拽
        .route("/api/workspace/overview", get(workspace::overview))
        .route("/api/sessions/{id}/board", post(workspace::set_board))
        // 养成层（P4）：候选经验落盘待审、人点头才落库；上下文占比用真实帧统计
        .route("/api/sessions/{id}/evolution", get(growth::list_session))
        .route("/api/evolution/pending", get(growth::list_pending))
        .route("/api/evolution/{id}/adopt", post(growth::adopt))
        .route("/api/evolution/{id}/reject", post(growth::reject))
        .route("/api/growth/profile", get(growth::profile))
        .route("/api/sessions/{id}/context-usage", get(growth::context_usage))
        // Agent 身份层（0021）：卡是真相源（改卡即改人格），enabled 只是运行开关
        .route("/api/agents", get(agents::list).post(agents::create))
        .route("/api/agents/{id}", delete(agents::delete))
        .route("/api/agents/{id}/card", get(agents::get_card).put(agents::put_card))
        .route("/api/agents/{id}/history", get(agents::history))
        .route("/api/agents/{id}/history/{stamp}", get(agents::history_item))
        // 学你（P4.5）：语料直接写卡；从聊天里提炼的规矩落成待点头候选
        .route("/api/agents/{id}/voice", post(agents::append_voice))
        .route("/api/agents/{id}/distill", post(agents::distill))
        .route("/api/agents/{id}/enabled", post(agents::toggle))
        .route("/api/skills", get(skills::list_skills).post(skills::create_skill))
        .route("/api/skills/{name}", delete(skills::delete_skill))
        .route("/api/skills/{name}/rename", post(skills::rename_skill))
        .route("/api/skills/absorb", post(skills::absorb_candidate))
        // 技能市场（P3）：索引只读、安装要校验和 + 权限确认、启停只改状态
        .route("/api/skills/market", get(skills::market_index))
        // 界面选了本地包：先只审不装（权限 + 校验和），用户确认后才走 install
        .route("/api/skills/inspect-local", post(skills::inspect_local))
        .route("/api/skills/install", post(skills::install_skill))
        .route("/api/skills/{name}/enabled", post(skills::set_skill_enabled))
        .route("/api/skills/{name}/open", post(skills::open_skill_dir))
        .route("/api/real-guard/snapshots", get(real_guard::snapshots))
        .route("/api/real-guard/preflight", post(real_guard::preflight))
        .route("/api/real-guard/rollback", post(real_guard::rollback))
        .route("/api/reveal", post(reveal::reveal_path))
        .route("/api/skills/{name}/raw", get(skills::skill_raw))
        // 项目进度卡（交接班）：按会话取工作区，不接前端传来的任意路径
        .route("/api/cognition", get(cognition::get).put(cognition::put))
        .route("/api/cognition/rebase", post(cognition::rebase))
        // 项目总纲（属于项目组的常驻流程/约定）：按会话工作区读写
        .route("/api/project-rules", get(project_rules::get).put(project_rules::put))
        .route("/api/screenshot", post(screenshot::capture))
        .route("/api/experience", get(experience::get).put(experience::put))
        .route("/api/sessions/{id}/thinking", get(sessions::thinking))
        .route("/api/sessions/{id}/memory_scope", post(sessions::set_memory_scope))
        .route("/api/sessions/{id}/todos", get(sessions::todos_get).put(sessions::todos_put))
        .route("/api/sessions/{id}/events/before", get(sessions::events_before))
        .route("/api/sessions/{id}/cancel", post(chat::cancel))
        .route("/api/sessions/{id}/ralph", post(sessions::ralph_reset))
        .route("/api/sessions/{id}/confirm", post(chat::confirm))
        .route("/api/self-improve/events", post(self_improve::push_event))
        .route("/api/self-improve/status", post(self_improve::push_status))
        .route("/api/settings", get(settings::get).put(settings::put))
        .route("/api/mcp/servers", get(mcp::list).put(mcp::save))
        .route("/api/mcp/servers/apply", post(mcp::apply))
        .route("/api/mcp/servers/{name}/reconnect", post(mcp::reconnect))
        // 设备鉴权：配对（唯一未鉴权入口 / 仅本机的码生成）与设备管理
        .route("/api/auth/pair/code", post(auth::pair_code))
        .route("/api/auth/pair", post(auth::pair))
        .route("/api/auth/sse-ticket", post(auth::sse_ticket))
        .route("/api/auth/devices", get(auth::list_devices))
        .route("/api/auth/devices/{id}", delete(auth::delete_device))
        .route("/api/settings/test", post(settings::test))
        .route("/api/settings/embedding/start", post(settings::start_embedding))
        .route("/api/memory/persona", get(memory::persona_get).put(memory::persona_put))
        .route(
            "/api/memory/preferences",
            get(memory::prefs_get).post(memory::prefs_post).delete(memory::prefs_delete),
        )
        .route("/api/memory/themes", get(memory::themes_get))
        .route("/api/memory/themes/pin", post(memory::theme_pin))
        .route("/api/memory/themes/{id}", delete(memory::theme_delete))
        .route("/api/memory/digests", get(memory::digests_get))
        .route("/api/memory/files", get(memory::files_get))
        .route("/api/memory/stats", get(memory::stats_get))
        .route("/api/memory/consolidate", post(memory::consolidate_post))
        .route("/api/memory/proposals", get(memory::proposals_get))
        .route("/api/memory/proposals/{id}/approve", post(memory::proposal_approve))
        .route("/api/memory/proposals/{id}/reject", post(memory::proposal_reject))
        .route("/api/schedules", get(schedule::list).post(schedule::create))
        .route("/api/schedules/{id}", delete(schedule::delete))
        .route("/api/schedules/{id}/toggle", post(schedule::toggle))
        .route("/api/schedules/{id}/run", post(schedule::run_now))
        .merge(crate::sse::routes());
    // 可选静态前端托管（`REAL_SERVE_WEB`，默认关）：`None` ⇒ 不注册回落，
    // 路由与行为与未加本模块时逐字节一致（桌面零变化）。开启时才挂 SPA 回落。
    web::with_web_fallback(app, web_root)
        .layer(cors)
        // Origin 守卫只防浏览器（不带 Origin 直接放行），因此它**不能**当鉴权，只做第一道收窄。
        .layer(axum::middleware::from_fn(origin_guard::guard))
        // 鉴权在最外层（最后挂的层最外层）：未鉴权请求在极早处被拒，
        // 且回环来源直接放行 ⇒ 桌面 Tauri 壳（打 127.0.0.1）体验零变化。
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth_guard::guard,
        ))
        .with_state(state)
}
