//! routes/agents.rs 的测试外置：身份层的**入库契约**（卡解析另有 `agent/persona/card.rs` 单测）。
//!
//! 这里只测仓储与绑定关系，不起 HTTP 栈：handler 是薄壳，真正的契约在 SQL 与唯一性约束上。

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

#[tokio::test]
async fn upsert_then_list_and_get() {
    let p = pool().await;
    repos::upsert_agent(&p, "aluo", "阿罗", "管归档", "📚", "", "h1")
        .await
        .unwrap();
    let rows = repos::list_agents(&p).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "阿罗");
    assert_eq!(rows[0].enabled, 1, "新建默认启用");

    // 再 upsert 同一个 id = 改，不是新增（卡是真相源，改名走这条路）
    repos::upsert_agent(&p, "aluo", "阿罗 v2", "管归档", "📚", "m", "h2")
        .await
        .unwrap();
    let rows = repos::list_agents(&p).await.unwrap();
    assert_eq!(rows.len(), 1, "同 id 必须覆盖，不许长出第二行");
    assert_eq!(rows[0].name, "阿罗 v2");
    assert_eq!(rows[0].card_hash, "h2");
    assert_eq!(rows[0].model, "m");
}

#[tokio::test]
async fn session_binding_roundtrip_and_unbind() {
    let p = pool().await;
    let s = repos::create_session(&p, "t", "t").await.unwrap();
    assert_eq!(repos::get_session_agent_id(&p, &s.id).await.unwrap(), None);

    repos::upsert_agent(&p, "aluo", "阿罗", "", "", "", "h").await.unwrap();
    repos::set_session_agent(&p, &s.id, "aluo").await.unwrap();
    assert_eq!(
        repos::get_session_agent_id(&p, &s.id).await.unwrap().as_deref(),
        Some("aluo")
    );
    // 参与者登记同步（solo 房那一行）
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_agents WHERE session_id = ?1")
        .bind(&s.id)
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 1);

    // 解绑：会话仍在，只是回到默认人格
    repos::set_session_agent(&p, &s.id, "").await.unwrap();
    assert_eq!(repos::get_session_agent_id(&p, &s.id).await.unwrap(), None);
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_agents WHERE session_id = ?1")
        .bind(&s.id)
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 0, "解绑必须清掉参与者登记");
}

#[tokio::test]
async fn deleting_an_agent_keeps_the_session_but_drops_the_binding() {
    let p = pool().await;
    let s = repos::create_session(&p, "t", "t").await.unwrap();
    repos::upsert_agent(&p, "aluo", "阿罗", "", "", "", "h").await.unwrap();
    repos::set_session_agent(&p, &s.id, "aluo").await.unwrap();

    repos::delete_agent(&p, "aluo").await.unwrap();
    assert!(repos::get_agent(&p, "aluo").await.unwrap().is_none());
    assert_eq!(
        repos::get_session_agent_id(&p, &s.id).await.unwrap(),
        None,
        "身份删了，任务不该跟着消失"
    );
    assert!(
        repos::get_session(&p, &s.id).await.unwrap().is_some(),
        "会话必须还在"
    );
}

#[tokio::test]
async fn disabled_agents_sort_last() {
    let p = pool().await;
    repos::upsert_agent(&p, "a", "A", "", "", "", "").await.unwrap();
    repos::upsert_agent(&p, "b", "B", "", "", "", "").await.unwrap();
    repos::set_agent_enabled(&p, "a", false).await.unwrap();
    let rows = repos::list_agents(&p).await.unwrap();
    assert_eq!(rows.last().unwrap().id, "a", "停用的排最后（列表先给能用的）");
}

// ── 学你：从聊天里提炼（P4.5）──

use super::parse_distill;

#[test]
fn distill_keeps_only_well_formed_rules() {
    let raw = r#"好的，结果如下：
{"voice":["这事儿我认","先别急着改","你就这么干"],"rules":[
  {"name":"先给结论","summary":"回答先给结论","evidence":"「先给结论」"},
  {"name":"没证据的","summary":"这条没有引用"},
  {"summary":"连名字都没有","evidence":"x"}
]}"#;
    let (voice, rules) = parse_distill(raw);
    assert_eq!(voice.len(), 3, "原话照收");
    assert_eq!(rules.len(), 1, "没名字/没证据的规矩一律丢");
    assert_eq!(rules[0]["name"], "先给结论");
}

#[test]
fn distill_handles_garbage_and_empty() {
    let (v, r) = parse_distill("这段里没有 JSON");
    assert!(v.is_empty() && r.is_empty());
    let (v2, r2) = parse_distill(r#"{"voice":["  "],"rules":[]}"#);
    assert!(v2.is_empty(), "空白语料不算语料");
    assert!(r2.is_empty());
}

#[test]
fn distill_drops_overlong_quotes() {
    let long = "字".repeat(200);
    let raw = format!(r#"{{"voice":["短句","{long}"],"rules":[]}}"#);
    let (voice, _) = parse_distill(&raw);
    assert_eq!(voice, vec!["短句".to_string()], "过长的不当语料（那是段落，不是口头习惯）");
}
