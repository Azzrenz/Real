//! 自适应装配：按场景 + 命中反馈动态调节每轮的内存预算、预取条数、判据深度与验证强度。
//! 默认保守（贴近既有定值）；`REAL_ADAPTIVE=0` 全部退回固定口径，便于 A/B 对照。
//!
//! 经验（自适应 / 有界）：所有调节都在有界区间内，且确定性（同输入同输出），不引入随机抖动以免破坏前缀缓存。
//! 经验（降级 / 成本）：命中率低时不加大预取（白预热），压力大时收紧预算；决策只给建议，开关仍握在调用方。
//! 经验（观测 / 对账）：决策记录进 status_json，便于核对「自适应是否真的按场景分档」。

use serde_json::json;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// 本轮决策（session_id → Decision）：装配期写入，router / 预取 / 编译读同一份。
static DECISIONS: OnceLock<Mutex<HashMap<String, Decision>>> = OnceLock::new();

fn decisions() -> &'static Mutex<HashMap<String, Decision>> {
    DECISIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 装配期登记本轮决策（覆盖写）。
pub fn remember(session_id: &str, decision: Decision) {
    if let Ok(mut m) = decisions().lock() {
        m.insert(session_id.to_string(), decision);
    }
}

/// 读本轮决策（未登记返回 None，调用方退回固定口径）。
pub fn decision_for(session_id: &str) -> Option<Decision> {
    decisions().lock().ok().and_then(|m| m.get(session_id).cloned())
}

/// 四个可调维度。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub scenario: &'static str,
    pub router_budget: usize,
    pub prefetch_n: usize,
    pub eval_k: usize,
    pub verifier: bool,
}

pub fn on() -> bool {
    !matches!(
        std::env::var("REAL_ADAPTIVE").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

/// 基础分档：场景越依赖经验/判据，给的装配预算越高。默认口径对齐既有常量。
fn base(scenario: &str) -> Decision {
    let (budget, prefetch, eval_k, verifier) = match scenario {
        "daw" | "coding" | "debug" => (1800, 4, 6, true),
        "ui" | "database" | "shell" => (1500, 3, 5, false),
        "agent" => (1600, 3, 6, true),
        _ => (1200, 2, 3, false),
    };
    let tag: &'static str = match scenario {
        "daw" => "daw",
        "coding" => "coding",
        "debug" => "debug",
        "ui" => "ui",
        "database" => "database",
        "shell" => "shell",
        "agent" => "agent",
        _ => "general",
    };
    Decision {
        scenario: tag,
        router_budget: budget,
        prefetch_n: prefetch,
        eval_k,
        verifier,
    }
}

fn decision_json(d: &Decision) -> serde_json::Value {
    json!({
        "scenario": d.scenario,
        "router_budget": d.router_budget,
        "prefetch_n": d.prefetch_n,
        "eval_k": d.eval_k,
        "verifier": d.verifier,
    })
}

/// 决策：场景为基础，命中率微调预取与预算。
/// `hit_rate` 取 warmup 的命中率百分比（0..100）；无数据传 0（不臆测）。
/// `pressure_high` 表示会话上下文压力高，收紧预算。
pub fn decide(goal: &str, hit_rate: f64, pressure_high: bool) -> Decision {
    if !on() {
        let mut d = base("general");
        d.router_budget = 1500;
        d.prefetch_n = 3;
        d.eval_k = 4;
        d.verifier = false;
        return d;
    }
    let scenario = crate::agent::eval::detect_scenario(goal);
    let mut d = base(scenario);

    // 命中率高 → 预取值得加大；命中率低 → 收敛，避免每轮白扫盘。
    if hit_rate >= 60.0 {
        d.prefetch_n = (d.prefetch_n + 1).min(6);
    } else if hit_rate < 15.0 {
        d.prefetch_n = d.prefetch_n.saturating_sub(1);
    }

    // 上下文压力大 → 收紧预算与判据深度，给推理留窗口。
    if pressure_high {
        d.router_budget = (d.router_budget * 7 / 10).max(600);
        d.eval_k = d.eval_k.saturating_sub(1);
    }

    d
}

/// 体检状态。
pub fn status_json() -> serde_json::Value {
    json!({
        "enabled": on(),
        "tiers": {
            "daw_coding_debug": decision_json(&base("daw")),
            "ui_database_shell": decision_json(&base("ui")),
            "agent": decision_json(&base("agent")),
            "general": decision_json(&base("general")),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daw_gets_larger_budget_than_general() {
        let daw = decide("做一个 ASIO 混音轨道", 0.0, false);
        let gen = decide("今天天气", 0.0, false);
        assert_eq!(daw.scenario, "daw");
        assert!(daw.router_budget > gen.router_budget);
        assert!(daw.verifier, "DAW 场景默认建议本地验证");
    }

    #[test]
    fn hit_rate_tunes_prefetch() {
        let cold = decide("修 bug", 0.0, false);
        let hot = decide("修 bug", 80.0, false);
        assert!(hot.prefetch_n > cold.prefetch_n, "命中率高应加大预取");
    }

    #[test]
    fn pressure_tightens_budget() {
        let normal = decide("写 Rust 测试", 0.0, false);
        let tight = decide("写 Rust 测试", 0.0, true);
        assert!(tight.router_budget < normal.router_budget);
        assert!(tight.eval_k <= normal.eval_k);
    }

    #[test]
    fn deterministic() {
        assert_eq!(decide("改界面样式", 30.0, false), decide("改界面样式", 30.0, false));
    }
}
