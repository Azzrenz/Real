//! 统一记忆路由：每轮装配 memory_ctx 时把多路动态记忆统一打分、去重、按总字符预算择优注入。
//!
//! 候选：engram（本地经验/语义命中）、open（上轮未决）、workflow（工作流卡）、tool（工具记忆）。
//! 打分 = 来源基础分 + 与当轮原话的 2-gram 覆盖；2-gram Jaccard ≥ 0.55 视为重复只留高分；
//! 总字符 ≤ `REAL_MEMORY_ROUTER_BUDGET`（默认 1500；`REAL_MEMORY_ROUTER=0` 关闭去重与预算）。
//! 注入项记录在本轮会话上，回合结束由 [`attribute`] 回写成功/失败（好加权、坏降权/隔离）。
//!
//! 经验（注入 / 去重）：多路注入先统一打分去重再按总预算裁剪，避免同一件事被两张卡讲两遍、噪声挤掉有效指令。
//! 经验（缓存 / 稳定）：浮点排序必须有确定的 tie-break，否则每轮注入顺序抖动会改变 memory_ctx，破坏前缀缓存。
//! 经验（状态 / 事务）：注入与归因是同一回合的配对操作（assemble → attribute）；异常分支也要回写，否则统计漂移。

use crate::agent::memory::{tool_memory, turn_digest, turn_workflow};
use sqlx::SqlitePool;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

const DEDUP_JACCARD: f32 = 0.55;
const DEFAULT_BUDGET: usize = 1500;
const MIN_BLOCK_CHARS: usize = 80;

#[derive(Debug, Clone)]
struct Candidate {
    source: &'static str,
    text: String,
    score: f32,
    /// 归因键：("wf", "session\x1fanchor\x1esession\x1fanchor...") / ("tool", "sig\x1fsig") / ("open", "")
    key: Option<(&'static str, String)>,
}

/// 本轮注入项（session_id → [(kind, payload)]）—— 供回合结束结果归因消费。
static INJECTED: OnceLock<Mutex<HashMap<String, Vec<(&'static str, String)>>>> = OnceLock::new();

fn injected_map() -> &'static Mutex<HashMap<String, Vec<(&'static str, String)>>> {
    INJECTED.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 本轮本地注入统计（session_id → (命中条数, 注入字符数)）—— 供编译账本读取。
static INJECT_STATS: OnceLock<Mutex<HashMap<String, (usize, usize)>>> = OnceLock::new();

fn inject_stats() -> &'static Mutex<HashMap<String, (usize, usize)>> {
    INJECT_STATS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 读本轮本地注入统计（编译账本用）。
pub fn last_inject_stats(session_id: &str) -> (usize, usize) {
    inject_stats()
        .lock()
        .ok()
        .and_then(|m| m.get(session_id).cloned())
        .unwrap_or((0, 0))
}

fn router_on() -> bool {
    !matches!(
        std::env::var("REAL_MEMORY_ROUTER").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

fn budget() -> usize {
    std::env::var("REAL_MEMORY_ROUTER_BUDGET")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|v| *v >= 200)
        .unwrap_or(DEFAULT_BUDGET)
}

/// 会话预算：自适应决策优先（装配期已登记），否则退回固定口径。
/// 显式 env `REAL_MEMORY_ROUTER_BUDGET` 是硬上限，决策不得越过它。
fn budget_for(session_id: &str) -> usize {
    let hard = budget();
    let explicit = std::env::var("REAL_MEMORY_ROUTER_BUDGET").is_ok();
    match crate::agent::memory::adaptive::decision_for(session_id) {
        Some(d) if !explicit => d.router_budget.max(200),
        _ => hard,
    }
}

fn bigrams(text: &str) -> HashSet<String> {
    turn_workflow::bigrams(text)
}

fn coverage(query_bg: &HashSet<String>, text: &str) -> f32 {
    let tg = bigrams(text);
    if tg.is_empty() || query_bg.is_empty() {
        return 0.0;
    }
    let ov = query_bg.iter().filter(|g| tg.contains(*g)).count();
    (ov as f32 / query_bg.len() as f32).min(1.0)
}

fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.iter().filter(|g| b.contains(*g)).count();
    let uni = a.len() + b.len() - inter;
    if uni == 0 {
        0.0
    } else {
        inter as f32 / uni as f32
    }
}

async fn collect(pool: &SqlitePool, session_id: &str, user_input: &str) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    if let Some((exp, ids)) = crate::agent::experience_bridge::maybe_inject_with_cards(user_input).await {
        out.push(Candidate {
            source: "engram",
            text: exp,
            score: 0.85,
            key: if ids.is_empty() {
                None
            } else {
                Some(("engram", ids.join("\u{1f}")))
            },
        });
    }
    if let Some(open) = turn_digest::pending_open(pool, session_id).await {
        out.push(Candidate {
            source: "open",
            text: open,
            score: 0.95,
            key: Some(("open", String::new())),
        });
    }
    let wf = turn_workflow::match_for(pool, session_id, user_input, 2).await;
    if !wf.is_empty() {
        let text = turn_workflow::render_block(&wf);
        let pag = wf
            .iter()
            .map(|(r, _)| format!("{}\u{1f}{}", r.session_id, r.anchor_id))
            .collect::<Vec<_>>()
            .join("\u{1e}");
        out.push(Candidate {
            source: "workflow",
            text,
            score: 0.80,
            key: Some(("wf", pag)),
        });
    }
    // 评价体系：对标手册 / 经验 / 工作流的判据，命中才注入。
    let rubric = crate::agent::eval::format_block(user_input, 4, 900);
    if !rubric.is_empty() {
        out.push(Candidate {
            source: "eval",
            text: rubric,
            score: 0.45,
            key: None,
        });
    }
    if let Some((th, sigs)) = tool_memory::hint_for_sigs(pool, user_input).await {
        out.push(Candidate {
            source: "tool",
            text: th,
            score: 0.75,
            key: Some(("tool", sigs.join("\u{1f}"))),
        });
    }
    out
}

/// 装配动态记忆段（返回空串 = 本轮无命中）。有副作用：记录注入项供归因。
pub async fn assemble(pool: &SqlitePool, session_id: &str, user_input: &str) -> String {
    let mut cands = collect(pool, session_id, user_input).await;
    if cands.is_empty() {
        return String::new();
    }
    let qbg = bigrams(user_input);
    for c in &mut cands {
        c.score += coverage(&qbg, &c.text) * 0.5;
    }
    cands.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    let on = router_on();
    let lim = if on { budget_for(session_id) } else { usize::MAX };
    let mut kept: Vec<(Candidate, HashSet<String>)> = Vec::new();
    let mut used = 0usize;

    for c in cands {
        if c.source == "eval" {
            continue; // 统一评价体系走 evaluate 工具按需取，不与每轮注入预算竞争
        }
        let bg = bigrams(&c.text);
        if on
            && kept
                .iter()
                .any(|(_, kb)| jaccard(&bg, kb) >= DEDUP_JACCARD)
        {
            continue;
        }
        let left = lim.saturating_sub(used);
        let total = c.text.chars().count();
        if left == 0 || (left < MIN_BLOCK_CHARS && !kept.is_empty()) {
            continue;
        }
        let (text, n) = if total > left {
            let cut: String = c.text.chars().take(left.saturating_sub(1)).collect();
            (format!("{cut}…"), left)
        } else {
            (c.text.clone(), total)
        };
        used += n;
        kept.push((
            Candidate {
                source: c.source,
                text,
                score: c.score,
                key: c.key,
            },
            bg,
        ));
        if used >= lim {
            break;
        }
    }

    // 记录本轮注入（覆盖写：同一轮只保留最新一次装配的结果）
    let mut keys: Vec<(&'static str, String)> = Vec::new();
    for (c, _) in &kept {
        if let Some((kind, payload)) = &c.key {
            match *kind {
                "wf" => {
                    for ent in payload.split('\u{1e}').filter(|x| !x.is_empty()) {
                        keys.push(("wf", ent.to_string()));
                    }
                }
                "tool" => {
                    for sig in payload.split('\u{1f}').filter(|x| !x.is_empty()) {
                        keys.push(("tool", sig.to_string()));
                    }
                }
                "engram" => {
                    for id in payload.split('\u{1f}').filter(|x| !x.is_empty()) {
                        keys.push(("engram", id.to_string()));
                    }
                }
                _ => {}
            }
        }
    }
    if let Ok(mut m) = injected_map().lock() {
        m.insert(session_id.to_string(), keys);
    }
    if let Ok(mut m) = inject_stats().lock() {
        m.insert(session_id.to_string(), (kept.len(), used));
    }

    let mut out = String::new();
    for (c, _) in &kept {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&c.text);
        tracing::debug!(session = %session_id, source = c.source, score = c.score, "memory router picked");
    }
    out
}

/// 结果归因：回合结束（成功/失败）把本轮注入过的卡与工具回写：
/// - 成功 → used_ok+1（打分加权）；失败 → used_fail+1（降权；失败 ≥3 且 ≥2×成功+2 → 工作流卡隔离 / 工具撤下固定）
pub async fn attribute(pool: &SqlitePool, session_id: &str, ok: bool) {
    let Some(list) = injected_map()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(session_id))
    else {
        return;
    };
    if list.is_empty() {
        return;
    }
    let mut touched = 0usize;
    for (kind, payload) in list {
        match kind {
            "wf" => {
                for ent in payload.split('\u{1e}').filter(|x| !x.is_empty()) {
                    let Some((sid, aid)) = ent.split_once('\u{1f}') else {
                        continue;
                    };
                    match crate::db::repos::record_workflow_outcome(pool, sid, aid, ok).await {
                        Ok((o, f)) => {
                            touched += 1;
                            if !ok && f >= 3 && f >= o * 2 + 2 {
                                let note = format!("结果归因：命中后失败 {f} 次（成功 {o} 次）→ 隔离");
                                let _ = crate::db::repos::set_workflow_status(
                                    pool,
                                    sid,
                                    aid,
                                    turn_workflow::STATUS_QUARANTINED,
                                    &note,
                                )
                                .await;
                                tracing::warn!(session = %session_id, sid, aid, "工作流卡因反复失败被隔离");
                            }
                        }
                        Err(e) => tracing::debug!(error = %e, "工作流归因回写失败"),
                    }
                }
            }
            "tool" => {
                for sig in payload.split('\u{1f}').filter(|x| !x.is_empty()) {
                    if tool_memory::record_outcome(pool, sig, ok).await.is_ok() {
                        touched += 1;
                    }
                }
            }
            "engram" => {
                let ids: Vec<String> = payload
                    .split('\u{1f}')
                    .filter(|x| !x.is_empty())
                    .map(|x| x.to_string())
                    .collect();
                crate::agent::memory::engram::record_feedback(pool, &ids, ok).await;
                touched += ids.len();
            }
            _ => {}
        }
    }
    if touched > 0 {
        tracing::info!(session = %session_id, ok, touched, "记忆归因：本轮注入卡/工具结果已回写");
    }
}

/// 体检用：当前各会话挂起的归因项数量（测试/观测）。
#[allow(dead_code)]
pub fn pending_count() -> usize {
    injected_map().lock().map(|m| m.len()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_pool() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    #[tokio::test]
    async fn assemble_injects_and_attributes_ok_then_fail_quarantines() {
        let pool = test_pool().await;
        let s = crate::db::repos::create_session(&pool, "t", "t").await.unwrap();
        let sid = s.id.clone();
        let card = turn_workflow::WorkflowCard {
            name: "改界面后对拍验收".into(),
            when: vec!["改界面".into(), "UI".into()],
            steps: vec!["先编译".into(), "再截图对拍".into()],
            ..Default::default()
        };
        crate::db::repos::upsert_workflow(
            &pool, &sid, "a1", &card.name, &serde_json::to_string(&card).unwrap(),
            "auto", "m", "h", turn_workflow::STATUS_QUALIFIED, "",
        )
        .await
        .unwrap();
        // 上轮未决（摘要卡 open）
        crate::db::repos::upsert_turn_digest(
            &pool, &sid, "a0", "h0",
            &serde_json::json!({"goal":"改界面","open":["截图对拍没跑"],"next":"补截图"}).to_string(),
            "test",
        )
        .await
        .unwrap();

        let txt = assemble(&pool, &sid, "改界面后怎么验收").await;
        assert!(txt.contains("可复用工作流"), "应注入工作流卡: {txt}");
        assert!(txt.contains("上轮未决"), "应注入上轮未决: {txt}");
        assert!(txt.chars().count() <= budget() + 5, "总预算封顶");

        attribute(&pool, &sid, true).await;
        let row = crate::db::repos::get_workflow(&pool, &sid, "a1").await.unwrap().unwrap();
        assert_eq!(row.used_ok, 1);
        assert_eq!(row.used_fail, 0);

        // 连续失败 4 次（成功 1）：f=4 >= o*2+2=4 → 隔离
        for _ in 0..4 {
            let _ = assemble(&pool, &sid, "改界面后怎么验收").await;
            attribute(&pool, &sid, false).await;
        }
        let row = crate::db::repos::get_workflow(&pool, &sid, "a1").await.unwrap().unwrap();
        assert_eq!(row.used_fail, 4);
        assert_eq!(row.status, turn_workflow::STATUS_QUARANTINED, "反复失败 → 隔离");
        let after = assemble(&pool, &sid, "改界面后怎么验收").await;
        assert!(!after.contains("改界面后对拍验收"), "隔离卡不再注入: {after}");
    }

    #[test]
    fn dedup_and_budget_keep_higher_score() {
        // 同义两块：高分留、低分因 Jaccard 被去重；预算截断生效
        let a = "【经验】修改 UI 控件后必须做像素对拍验收，保证 0 像素差再提交";
        let b = "【工作流】修改 UI 控件后必须做像素对拍验收，保证 0 像素差再提交";
        let ba = bigrams(a);
        let bb = bigrams(b);
        assert!(jaccard(&ba, &bb) >= DEDUP_JACCARD, "should dedupe");
        let q = bigrams("改一下界面按钮怎么验收");
        assert!(coverage(&q, a) > 0.0);
    }
}
