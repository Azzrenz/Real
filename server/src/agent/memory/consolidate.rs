//! 记忆离线整理：每 24h（且无活跃 run 时）扫工作流注册表 ——
//! 同名合并、跨会话复现晋升全局卡、0 命中过时退休、工具使用晋升、长期记忆提案，并写 `memory_consolidations` 审计。
//!
//! 经验（幂等 / 巡检）：周期按「上次成功时间 ≥ 周期」判定而不是内存计时，重启后不会重跑；整理必须可重入幂等。
//! 经验（安全 / 可追溯）：自动流程只改状态列或出提案，不代写用户可读的长期笔记；每次动作留审计行。
//! env：`REAL_MEMORY_CONSOLIDATE=0` 关；`REAL_MEMORY_CONSOLIDATE_PERIOD_HOURS` 默认 24。

use crate::agent::memory::turn_workflow::{
    card_of, fnv1a_hex, normalize, WorkflowCard, STATUS_QUALIFIED, STATUS_RETIRED,
};
use crate::error::AppResult;
use crate::state::AppState;
use serde::Serialize;
use sqlx::SqlitePool;
use std::collections::{BTreeMap, HashSet};

/// 自动卡 0 命中保留天数，超过则退休
pub const RETIRE_DAYS: i64 = 14;
/// 同名卡跨多少不同会话复现 → 晋升全局卡
pub const PROMOTE_MIN_SESSIONS: usize = 2;
/// 默认整理周期（小时）
const PERIOD_HOURS_DEFAULT: f64 = 24.0;

#[derive(Debug, Default, Clone, Serialize)]
pub struct ConsolidateReport {
    pub scanned: usize,
    pub merged: usize,
    pub promoted: usize,
    pub retired_stale: usize,
    pub promoted_tools: usize,
    pub active: usize,
}

/// 开关（默认开；`REAL_MEMORY_CONSOLIDATE=0/off/false` 关）
pub fn enabled() -> bool {
    !matches!(
        std::env::var("REAL_MEMORY_CONSOLIDATE").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

fn period_hours() -> f64 {
    std::env::var("REAL_MEMORY_CONSOLIDATE_PERIOD_HOURS")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| *v >= 1.0)
        .unwrap_or(PERIOD_HOURS_DEFAULT)
}

/// 归一名：去空白/标点、转小写——用来判「同名卡」
fn name_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation())
        .collect::<String>()
        .to_lowercase()
}

fn push_uniq(dst: &mut Vec<String>, src: &[String]) {
    for s in src {
        let t = s.trim();
        if t.is_empty() {
            continue;
        }
        if !dst.iter().any(|x| x == t) {
            dst.push(t.to_string());
        }
    }
}

/// 合并一组同名卡：并集 when/steps/watch/verify，evidence 取最长；再走 normalize 封顶。
fn merge_cards(cards: &[WorkflowCard]) -> WorkflowCard {
    let mut out = WorkflowCard::default();
    for c in cards {
        if out.name.is_empty() {
            out.name = c.name.clone();
        }
        push_uniq(&mut out.when, &c.when);
        push_uniq(&mut out.steps, &c.steps);
        push_uniq(&mut out.watch, &c.watch);
        push_uniq(&mut out.verify, &c.verify);
        if c.evidence.chars().count() > out.evidence.chars().count() {
            out.evidence = c.evidence.clone();
        }
    }
    normalize(out)
}

/// 整理一轮（确定性）。返回统计；每次都会写一行 `memory_consolidations` 审计。
pub async fn run_once(pool: &SqlitePool, trigger_src: &str) -> AppResult<ConsolidateReport> {
    let rows = crate::db::repos::list_workflows(pool).await?;
    let mut rep = ConsolidateReport {
        scanned: rows.len(),
        ..Default::default()
    };

    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, r) in rows.iter().enumerate() {
        if r.status == STATUS_RETIRED {
            continue;
        }
        let key = name_key(&r.name);
        if key.is_empty() {
            continue;
        }
        groups.entry(key).or_default().push(i);
    }

    for (key, idxs) in &groups {
        // 最优卡：hits 高 > 步骤多 > 新
        let mut order = idxs.clone();
        order.sort_by(|&ia, &ib| {
            let (a, b) = (&rows[ia], &rows[ib]);
            b.hits
                .cmp(&a.hits)
                .then_with(|| {
                    let sa = card_of(a).map(|c| c.steps.len()).unwrap_or(0);
                    let sb = card_of(b).map(|c| c.steps.len()).unwrap_or(0);
                    sb.cmp(&sa)
                })
                .then_with(|| b.created_at.cmp(&a.created_at))
        });
        let best = &rows[order[0]];

        // 复现晋升：≥N 个不同非空会话都提炼过同名卡
        let sessions: HashSet<&str> = order
            .iter()
            .map(|&i| rows[i].session_id.as_str())
            .filter(|s| !s.is_empty())
            .collect();
        if sessions.len() >= PROMOTE_MIN_SESSIONS {
            let cards: Vec<WorkflowCard> = order.iter().filter_map(|&i| card_of(&rows[i])).collect();
            if !cards.is_empty() {
                let merged = merge_cards(&cards);
                if let Ok(card_json) = serde_json::to_string(&merged) {
                    let hash = fnv1a_hex(card_json.as_bytes());
                    let anchor = format!("promo-{}", &fnv1a_hex(key.as_bytes())[..12]);
                    let global = rows
                        .iter()
                        .find(|r| r.session_id.is_empty() && r.anchor_id == anchor);
                    let unchanged = global
                        .map(|g| g.source_hash == hash && g.status == STATUS_QUALIFIED)
                        .unwrap_or(false);
                    let note = format!(
                        "晋升：{} 个会话复现（合并 {} 张）",
                        sessions.len(),
                        order.len()
                    );
                    if crate::db::repos::upsert_workflow(
                        pool,
                        "",
                        &anchor,
                        &merged.name,
                        &card_json,
                        "consolidated",
                        "",
                        &hash,
                        STATUS_QUALIFIED,
                        &note,
                    )
                    .await
                    .is_ok()
                        && !unchanged
                    {
                        rep.promoted += 1;
                    }
                }
            }
        }

        // 其余同组卡退休（种子/全局卡不动）
        for &i in order.iter().skip(1) {
            let r = &rows[i];
            if r.session_id.is_empty() || r.source == "workbuddy" {
                continue;
            }
            let note = format!(
                "合并：同名卡保留 {}/{}（hits {}）",
                best.session_id, best.anchor_id, best.hits
            );
            if crate::db::repos::set_workflow_status(
                pool,
                &r.session_id,
                &r.anchor_id,
                STATUS_RETIRED,
                &note,
            )
            .await
            .is_ok()
            {
                rep.merged += 1;
            }
        }
    }

    // 过时退休：auto 卡、0 命中、超过 RETIRE_DAYS 天
    let stale: Vec<(String, String)> = sqlx::query_as(
        "SELECT session_id, anchor_id FROM turn_workflows
          WHERE source = 'auto' AND status = 'qualified' AND hits = 0
            AND (julianday('now') - julianday(created_at)) >= ?1",
    )
    .bind(RETIRE_DAYS as f64)
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    for (sid, aid) in stale {
        let note = format!("过时：{RETIRE_DAYS} 天 0 命中");
        if crate::db::repos::set_workflow_status(pool, &sid, &aid, STATUS_RETIRED, &note)
            .await
            .is_ok()
        {
            rep.retired_stale += 1;
        }
    }

    // 工具记忆：高频辅助工具/脚本 → 固定工具（落常用脚本库 scripts/）
    if let Ok(tp) = crate::agent::memory::tool_memory::promote_due(pool).await {
        rep.promoted_tools = tp.promoted_scripts + tp.promoted_patterns;
    }

    // 长期记忆：跨会话复现晋升的工作流 → 长期事实 add 提案（只出提案，批准才写入 facts/）
    let _ = crate::agent::memory::facts::propose_from_workflows(pool).await;

    rep.active = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM turn_workflows WHERE status = 'qualified'",
    )
    .fetch_one(pool)
    .await
    .unwrap_or(0) as usize;

    let stats = serde_json::to_string(&rep).unwrap_or_else(|_| "{}".into());
    crate::db::repos::record_consolidation(pool, trigger_src, &stats).await?;
    Ok(rep)
}

/// 后台整理器：启动后先看是否到期（首启立即跑一次），此后每小时检查一次，
/// 距上次 ≥ period（默认 24h）且没有活跃 run 时整理。
pub fn spawn_consolidator(state: AppState) {
    if !enabled() {
        return;
    }
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(std::time::Duration::from_secs(3600));
        iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            iv.tick().await;
            let due_hours: f64 = sqlx::query_scalar(
                "SELECT COALESCE((julianday('now') - julianday(MAX(ran_at))) * 24.0, 1e9)
                   FROM memory_consolidations",
            )
            .fetch_one(&state.pool)
            .await
            .unwrap_or(1e9);
            if due_hours < period_hours() {
                continue;
            }
            let busy = state.cancels.lock().map(|m| !m.is_empty()).unwrap_or(false);
            if busy {
                continue; // 有任务在跑：下个 tick 再看
            }
            match run_once(&state.pool, "auto").await {
                Ok(r) => tracing::info!(
                    scanned = r.scanned,
                    merged = r.merged,
                    promoted = r.promoted,
                    retired_stale = r.retired_stale,
                    promoted_tools = r.promoted_tools,
                    active = r.active,
                    "记忆离线整理完成（工作流注册表 + 工具记忆）"
                ),
                Err(e) => tracing::warn!(error = %e, "记忆离线整理失败（下个周期重试）"),
            }
        }
    });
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

    fn card(name: &str, steps: &[&str]) -> String {
        serde_json::to_string(&WorkflowCard {
            name: name.into(),
            when: if name.contains("对拍") { vec!["对拍".into(), "改 UI".into()] } else { vec!["进程".into()] },
            steps: steps.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        })
        .unwrap()
    }

    #[tokio::test]
    async fn consolidates_duplicates_promotes_recurring_and_retires_stale() {
        let pool = test_pool().await;
        // 同名卡出现在两个会话 → 合并 + 晋升全局
        crate::db::repos::upsert_workflow(
            &pool, "s1", "a1", "改 UI 后对拍", &card("改 UI 后对拍", &["先编译", "再对拍"]),
            "auto", "m", "h1", STATUS_QUALIFIED, "",
        ).await.unwrap();
        crate::db::repos::upsert_workflow(
            &pool, "s2", "a2", "改 UI 后对拍", &card("改 UI 后对拍", &["先编译", "跑门禁", "再对拍"]),
            "auto", "m", "h2", STATUS_QUALIFIED, "",
        ).await.unwrap();
        // 另一张单会话卡保持原样
        crate::db::repos::upsert_workflow(
            &pool, "s3", "a3", "查进程占用", &card("查进程占用", &["查端口", "杀进程"]),
            "auto", "m", "h3", STATUS_QUALIFIED, "",
        ).await.unwrap();

        let rep = run_once(&pool, "test").await.unwrap();
        assert_eq!(rep.promoted, 1, "两会话复现 → 晋升一张全局卡");
        assert_eq!(rep.merged, 1, "两张同名自动卡 → 留一退一");
        assert!(rep.active >= 2, "全局晋升卡 + 单会话卡 + 种子");

        // 全局晋升卡可被任意会话命中
        let hits = crate::agent::memory::turn_workflow::match_for(
            &pool, "s9", "改 UI 后对拍怎么验收", 2,
        )
        .await;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0.source, "consolidated");
        // 合并后的步骤并集保留三步
        assert_eq!(hits[0].1.steps.len(), 3);

        // 再跑：不再晋升；晋升卡已有命中成为规范版，残余同名本地卡被并掉（收敛到一张）
        let rep2 = run_once(&pool, "test").await.unwrap();
        assert_eq!(rep2.promoted, 0);
        assert!(rep2.merged <= 1);
        // 第三次：完全幂等
        let rep3 = run_once(&pool, "test").await.unwrap();
        assert_eq!(rep3.promoted, 0);
        assert_eq!(rep3.merged, 0);
    }

    #[tokio::test]
    async fn stale_zero_hit_auto_cards_retire() {
        let pool = test_pool().await;
        crate::db::repos::upsert_workflow(
            &pool, "s1", "old", "旧做法", &card("旧做法", &["一步", "两步"]),
            "auto", "m", "h", STATUS_QUALIFIED, "",
        ).await.unwrap();
        // 把 created_at 拨回 30 天前
        sqlx::query("UPDATE turn_workflows SET created_at = datetime('now', '-30 days') WHERE anchor_id = 'old'")
            .execute(&pool).await.unwrap();
        let rep = run_once(&pool, "test").await.unwrap();
        assert_eq!(rep.retired_stale, 1);
        let row = crate::db::repos::get_workflow(&pool, "s1", "old").await.unwrap().unwrap();
        assert_eq!(row.status, STATUS_RETIRED);
        // 审计表有行
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_consolidations")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(n, 1);
    }
}
