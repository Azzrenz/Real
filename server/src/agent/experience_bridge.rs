//! 本地经验提醒桥接：把 D:/606 的经验系统接进 Real 的 Agent 主路径。
//!
//! 设计原则（对齐用户方向）：
//!   - 本地负责"常驻记忆 + 判断何时提醒"，云端（模型）负责"当前任务 + 消费短提醒"
//!   - 命中才注入，不命中不打扰；不每轮灌上下文
//!   - 任何失败静默 —— 经验提醒是增益，不能挡住主流程
//!   - 零硬编码路径检测之外的副作用：只在 DAW 相关任务上触发

use std::time::Duration;

/// 经验系统根目录（绝对路径，收口）
const EXP_HOME: &str = r"D:\606\2026-12-17-23-02-05";
const SCRIPT: &str = r"D:\606\2026-12-17-23-02-05\exp_assistant.py";

/// 是否值得查经验库。
///
/// 历史教训：硬编码词表（DAW_SIGNALS）会把"点不到""显示错位""继续你的"这类
/// 自然语言症状全部漏掉——用户实测"Rio 跑的几轮一点经验都没用到"就是这个词表害的。
/// 现在改为：Rust 侧只做极廉价的"是否有中文/技术符号"预筛（避免纯闲聊起进程），
/// 真正的触发判定交给 Python 侧 exp_assistant.has_trigger（词表 + 语义双门槛）。
/// 语义门槛实测：真实痛点 sim 0.68-0.82，闲聊 0.45-0.47，阈值 0.60。
fn is_daw_task(user_input: &str) -> bool {
    // 极宽预筛：只要不是明显的纯英文问候/空串，都交给 Python 判定。
    // 宁可多起一次进程（本地 <0.5s），不可漏掉自然语言症状。
    let s = user_input.trim();
    if s.len() < 4 {
        return false;
    }
    // 纯 ASCII 短语直接跳过（如 "ok"/"yes"/"hello"），中文或有实质内容才查
    s.chars().any(|c| !c.is_ascii_alphanumeric() && !c.is_ascii_punctuation())
        || s.len() >= 8
}

/// 调用本地经验系统，返回"固定规则 + 例行检查 + 知识检索"（关键词命中时）。
/// 知识检索内置双门槛：关键词命中（TRIGGER_WORDS）+ 相似度≥0.55，
/// 命中才注入、不命中只有规则+清单 —— 即用户要的"关键词命中自动灌输"。
/// 模型也可主动调 recall_experience 工具做更精准的查询（双通道）。
/// 同步调用，超时 8s，失败静默。
async fn query_experience(user_input: &str) -> Option<String> {
    let brief: String = user_input.chars().take(160).collect();
    let out = tokio::time::timeout(Duration::from_secs(30), async {
        tokio::task::spawn_blocking(move || {
            // all = 固定规则 + 例行检查 + 知识检索；
            // 知识检索内置关键词门槛（TRIGGER_WORDS）+ 相似度门槛（0.55），
            // 命中才注入、不命中不打扰 —— 即"关键词命中自动灌输"。
            std::process::Command::new("python")
                .arg(SCRIPT)
                .arg("all")
                .arg(&brief)
                .current_dir(EXP_HOME)
                .output()
        })
        .await
    })
    .await
    .ok()?   // timeout
    .ok()?   // JoinError
    .ok()?;  // std::io::Result

    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() || text.contains("(未命中)") {
        return None;
    }
    Some(text)
}

/// 在 prompt 里注入经验提醒。命中才返回带标记的一段，否则 None。
/// 只在 DAW 任务上触发；失败静默。
///
/// 路径（Engram 式分层）：
/// 1) **静态表快路径**：进程内 n-gram 哈希查表（固定规则 + 例行检查 + 指令卡），
///    零模型、零子进程、零 embedding 服务依赖 —— 毫秒级、永远可用；
/// 2) 快路径未命中 **且** `REAL_EXP_PY_FALLBACK=1` 时，才回退 Python 语义召回（bge-m3 8082 需在线）。
/// 返回命中文本 + 命中的经验卡 ID（供回合结束按结果做归因加权/隔离）。
pub async fn maybe_inject_with_cards(user_input: &str) -> Option<(String, Vec<String>)> {
    if !is_daw_task(user_input) {
        return None;
    }
    let (reminder, ids) = if crate::agent::memory::engram::enabled() {
        match crate::agent::memory::engram::lookup_with_cards(user_input).await {
            Some((local, ids)) => (local, ids),
            None => {
                // 每轮自动注入默认**不起** Python 语义（实测一次 ~13s）：`REAL_EXP_SEMANTIC_PER_TURN=1` 才回退
                if !crate::agent::memory::engram::per_turn_semantic() {
                    return None;
                }
                if !crate::agent::memory::engram::ensure_embedding().await {
                    return None;
                }
                (query_experience(user_input).await?, Vec::new())
            }
        }
    } else {
        // 关掉静态表 = 回到旧 Python 路径（bge 在线才有产出）
        (query_experience(user_input).await?, Vec::new())
    };
    // 硬预算：整段不超过 1200 字，避免挤占上下文（用户"省上下文"原则）
    let capped: String = reminder.chars().take(1200).collect();
    Some((
        format!(
            "[本地经验提醒 · 命中历史教训，仅供参考，最终判断归你]\n{capped}\n[/本地经验提醒]"
        ),
        ids,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daw_task_detected() {
        assert!(is_daw_task("播放指针不动怎么修"));
        assert!(is_daw_task("Clef 的门禁一直红灯"));
        assert!(is_daw_task("ASIO 对接"));
    }

    #[test]
    fn non_daw_task_ignored() {
        // Rust 层现在只做极宽预筛（挡纯 ASCII 短问候/空串），
        // 真正的"要不要提醒"由 Python 的 has_trigger（词表+语义）判定。
        assert!(!is_daw_task(""));
        assert!(!is_daw_task("ok"));
        assert!(!is_daw_task("yes"));
    }

    #[test]
    fn natural_language_symptom_passes_prefilter() {
        // 用户实测痛点：这些自然语言症状过去被硬词表漏掉，现在必须过预筛
        assert!(is_daw_task("这个软件最大的问题是点它点击不到"));
        assert!(is_daw_task("全部开干，继续你的"));
        assert!(is_daw_task("排列五今天开什么号")); // 交给 Python 语义层拒绝
    }
}
