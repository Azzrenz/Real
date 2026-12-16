//! 工作台层的测试：账本切窗、下一定时、看板写入。
//!
//! 刻意不测 handler 的 JSON 形状 —— 那只会在每次调字段时改一次测试。
//! 这里测的是**会被算错的东西**：时间窗边界、只改 board 不改 updated_at。

use crate::db::repos;
use sqlx::SqlitePool;

async fn pool() -> SqlitePool {
    let p = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("内存库");
    sqlx::migrate!("./migrations").run(&p).await.expect("跑完整迁移");
    p
}

async fn turn(pool: &SqlitePool, sid: &str, seq: i64, cost: f64, at: &str, agent: &str) {
    sqlx::query(
        "INSERT INTO turn_logs
            (session_id, seq, user_input, answer_digest, keywords, files, created_at,
             cost_yuan, input_tokens, output_tokens, cached_tokens, agent_id, model)
         VALUES (?1, ?2, 'q', 'a', '[]', '[]', ?3, ?4, 100, 10, 90, ?5, 'm')",
    )
    .bind(sid)
    .bind(seq)
    .bind(at)
    .bind(cost)
    .bind(agent)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn ledger_window_excludes_older_turns() {
    let p = pool().await;
    for (i, at) in ["2026-11-10T10:00:00+00:00", "2026-11-14T10:00:00+00:00", "2026-11-14T12:00:00+00:00"]
        .iter()
        .enumerate()
    {
        turn(&p, "s1", i as i64 + 1, 0.5, at, "aluo").await;
    }
    let all = repos::ledger_since(&p, "2026-11-01T00:00:00+00:00").await.unwrap();
    assert_eq!(all.calls, 3);
    assert!((all.cost_yuan - 1.5).abs() < 1e-9);

    let today = repos::ledger_since(&p, "2026-11-14T00:00:00+00:00").await.unwrap();
    assert_eq!(today.calls, 2, "11-10 那一笔必须落在窗外");
    assert!((today.cost_yuan - 1.0).abs() < 1e-9);
    assert_eq!(today.input_tokens, 200, "窗口内的 token 才累加");
}

/// 空账本必须返回 0，而不是 500。
/// 真踩过：`COALESCE(SUM(cost_yuan), 0)` 在空表上返回 INTEGER 0，sqlx 解 f64 直接类型不匹配，
/// 于是"刚装好还没花过钱"的新库打开工作台就是一片红。
#[tokio::test]
async fn empty_ledger_returns_zeros() {
    let p = pool().await;
    let t = repos::ledger_since(&p, "2026-11-01T00:00:00+00:00").await.unwrap();
    assert_eq!(t.calls, 0);
    assert_eq!(t.cost_yuan, 0.0);
    assert_eq!(t.input_tokens, 0);
    let by = repos::ledger_by_agent(&p, "2026-11-01T00:00:00+00:00").await.unwrap();
    assert!(by.is_empty(), "空表不该凭空长出一行");
}

#[tokio::test]
async fn ledger_breaks_down_by_agent() {
    let p = pool().await;
    let since = "2026-11-01T00:00:00+00:00";
    turn(&p, "s1", 1, 0.2, "2026-11-14T01:00:00+00:00", "aluo").await;
    turn(&p, "s1", 2, 0.1, "2026-11-14T02:00:00+00:00", "aluo").await;
    turn(&p, "s2", 1, 0.4, "2026-11-14T03:00:00+00:00", "").await;
    let rows = repos::ledger_by_agent(&p, since).await.unwrap();
    assert_eq!(rows[0].0, "", "花的多的排前面（默认人格 0.4）");
    assert!((rows[0].1 - 0.4).abs() < 1e-9);
    let aluo = rows.iter().find(|r| r.0 == "aluo").expect("必须有 aluo 那一行");
    assert_eq!(aluo.2, 2, "轮数按 Agent 分别计");
    assert!((aluo.1 - 0.3).abs() < 1e-9);
}

#[tokio::test]
async fn next_scheduled_picks_the_earliest_enabled() {
    let p = pool().await;
    let mk = |id: &str, enabled: i64, at: &str| {
        let p = p.clone();
        let (id, at) = (id.to_string(), at.to_string());
        async move {
            sqlx::query(
                "INSERT INTO scheduled_jobs (id, name, prompt, cron_expr, enabled, next_run_at, created_at)
                 VALUES (?1, ?1, 'p', '* * * * *', ?2, ?3, '2026-11-01T00:00:00+00:00')",
            )
            .bind(&id)
            .bind(enabled)
            .bind(&at)
            .execute(&p)
            .await
            .unwrap();
        }
    };
    mk("later", 1, "2026-11-15T09:00:00+00:00").await;
    mk("sooner", 1, "2026-11-14T23:00:00+00:00").await;
    mk("off", 0, "2026-11-14T01:00:00+00:00").await;
    let got = repos::next_scheduled(&p).await.unwrap().expect("应有一条");
    assert_eq!(got.0, "sooner", "停用的不参与，最早的排第一");
}

#[tokio::test]
async fn board_write_keeps_updated_at() {
    let p = pool().await;
    let s = repos::create_session(&p, "t", "t").await.unwrap();
    let before = repos::get_session(&p, &s.id).await.unwrap().unwrap().updated_at;
    repos::set_session_board(&p, &s.id, "doing").await.unwrap();
    let after = repos::get_session(&p, &s.id).await.unwrap().unwrap();
    assert_eq!(after.board, "doing");
    assert_eq!(
        after.updated_at, before,
        "拖看板不是任务有进展：改 updated_at 会把任务列表顺序整片打乱"
    );
}
