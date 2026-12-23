//! 工具信封参数域：单次工具调用的超时预算与自动验证开关。
//!
//! 从 `workflow.rs` 归位而来。这些是「策略参数」，不是循环状态——
//! 内核不认识具体域，只负责遍历注册表询问域自己的超时地板。

/// 工具默认超时（秒，REAL_TOOL_TIMEOUT_SECS 可覆盖）
pub const TOOL_TIMEOUT_DEFAULT: u64 = 60;

/// 信封超时（秒）：域地板上浮 + 参数 timeout+15s 余量——工具自身超时先触发，信封只兜死锁。
pub fn verify_auto_enabled() -> bool {
    match std::env::var("REAL_VERIFY_AUTO") {
        Ok(v) => !matches!(v.trim().to_lowercase().as_str(), "off" | "0" | "false" | "no"),
        Err(_) => true,
    }
}

pub fn tool_envelope_secs(env_default: u64, tool: &str, args: &serde_json::Value) -> u64 {
    let mut t = env_default;
    // 域工具超时地板：内核不认识具体域，遍历注册表询问——
    for d in crate::domains::registered() {
        if let Some(floor) = d.tool_timeout_floor(tool) {
            t = t.max(floor);
        }
    }
    if let Some(n) = args.get("timeout").and_then(|v| v.as_i64()) {
        if n > 0 {
            t = t.max(n as u64 + 15);
        }
    }
    // `run` 的「按进程等待」特权：构建/安装类长命令由**内核**强制后台 + 等进程退出，
    // 期间可能合法地盯上几十分钟。信封若还是 60s 就会在进程还活着时把它掐断——
    // 那就又变成"按时间判定"了。故给这类调用放宽到「进程等待预算 + 余量」。
    if tool == "run" {
        let waits_process = args.get("wait_exit").and_then(|v| v.as_bool()).unwrap_or(false)
            || args.get("background").and_then(|v| v.as_bool()).unwrap_or(false)
            || args
                .get("command")
                .and_then(|v| v.as_str())
                .map(|c| crate::tools::cmd_tools::process_judged_reason(c).is_some())
                .unwrap_or(false);
        if waits_process {
            t = t.max(crate::tools::cmd_tools::run_wait_budget_secs() + 120);
        }
    }
    t
}

/// 可以并发执行的只读工具（无副作用、互不依赖）。写/跑类不在内：它们要过确认门、
/// 要按顺序记账，走原来的串行路径。
pub fn is_parallel_readonly(name: &str) -> bool {
    matches!(
        name,
        // 设计评审/规范检查：只读文件、只出结论，不落盘（project_state 会写状态，不在内）
        "read" | "list" | "search" | "proc_status" | "web_fetch" | "web_search"
            | "design_memory_search" | "design_critique" | "design_lint" | "evaluate"
    )
}
