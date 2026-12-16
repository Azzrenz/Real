//! 养成层测试：候选去重 / 决定留痕 / 记忆落盘 / 占比实数。
//!
//! 刻意不测 HTTP 形状——真正会错的是「同一条经验被建议两遍」「采纳了却没落盘」
//! 「占比加起来不是 100%」这类账目问题。

use super::segments;
use crate::agent::evolution;
use crate::db::repos;
use crate::routes::skills;
use serde_json::json;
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

fn item(kind: &str, name: &str, evidence: &str) -> serde_json::Value {
    json!({
        "type": kind, "name": name, "summary": "一句话经验",
        "evidence": evidence, "category": "工程", "body": "步骤一\n步骤二",
    })
}

#[tokio::test]
async fn persist_dedupes_open_candidates() {
    let p = pool().await;
    let items = vec![item("skill", "月报归档", "工具 write 第 2 步")];
    let first = evolution::persist_candidates(&p, "s1", "aluo", items.clone()).await;
    assert_eq!(first.len(), 1);
    assert!(first[0]["id"].as_i64().unwrap() > 0, "必须带回 id，界面才有对象可点");

    // 二次复盘又建议同一件事：不新增行（否则每次跑完都提醒一遍）
    let again = evolution::persist_candidates(&p, "s1", "aluo", items).await;
    assert!(again.is_empty(), "已在待定的同名候选不该重复入账");
    assert_eq!(evolution::pending(&p, 50).await.unwrap().len(), 1);
}

#[tokio::test]
async fn drops_items_without_evidence_before_hitting_db() {
    let p = pool().await;
    let items = vec![item("skill", "没证据", "  "), item("memory", "有证据", "用户原话")];
    let out = evolution::persist_candidates(&p, "s1", "", items).await;
    assert_eq!(out.len(), 1);
    assert_eq!(out[0]["name"], "有证据");
}

#[tokio::test]
async fn rejected_can_be_suggested_again() {
    let p = pool().await;
    let items = vec![item("skill", "重启排障", "工具 run")];
    let out = evolution::persist_candidates(&p, "s1", "", items.clone()).await;
    let id = out[0]["id"].as_i64().unwrap();
    assert!(evolution::decide(&p, id, "rejected", "").await.unwrap());
    // 人否过的不代表永远不许再提：再来一次应当能重新入账
    let again = evolution::persist_candidates(&p, "s1", "", items).await;
    assert_eq!(again.len(), 1, "被忽略的经验下次复盘可以再出现");
}

#[tokio::test]
async fn decide_only_once() {
    let p = pool().await;
    let out = evolution::persist_candidates(&p, "s1", "", vec![item("memory", "约定", "用户原话")]).await;
    let id = out[0]["id"].as_i64().unwrap();
    assert!(evolution::decide(&p, id, "adopted", "agent:real/约定").await.unwrap());
    assert!(!evolution::decide(&p, id, "rejected", "").await.unwrap(), "已决的不能再改");
    let c = evolution::get(&p, id).await.unwrap().unwrap();
    assert_eq!(c.status, "adopted");
    assert_eq!(c.adopted_ref, "agent:real/约定");
}

#[tokio::test]
async fn memory_adoption_lands_as_workspace_conclusion() {
    let p = pool().await;
    let s = repos::create_session(&p, "测试任务", "").await.unwrap();
    repos::set_session_workspace(&p, &s.id, "D:/ws").await.unwrap();

    let key = super::write_memory_candidate(&p, &s.id, "aluo", "归档月报", "按月份归档", "工具 write 第 2 步")
        .await
        .unwrap();
    assert_eq!(key, "agent:aluo/归档月报", "键前缀标归属");

    let row = repos::recall_memory_by_key(&p, "D:/ws", &key)
        .await
        .unwrap()
        .expect("记忆必须真的落库");
    assert_eq!(row.record_type, "conclusion", "结论型才会跨会话被带出");
    assert_eq!(row.scope, "workspace");
    assert!(row.value.contains("证据"), "证据要跟着走，不能只剩结论");
}

#[test]
fn segments_are_real_shares_of_total() {
    let p = json!({
        "instructions_bytes": 3000, "tools_bytes": 4000, "messages_bytes": 1000,
        "tool_output_bytes": 1500, "reasoning_bytes": 300, "call_def_bytes": 200,
    });
    let seg = segments(&p);
    let sum: f64 = seg.iter().map(|s| s["share"].as_f64().unwrap()).sum();
    assert!((sum - 1.0).abs() < 1e-9, "占比必须先自己加满 100%");
    let total: u64 = seg.iter().map(|s| s["bytes"].as_u64().unwrap()).sum();
    assert_eq!(total, 10_000);
}

#[test]
fn empty_snapshot_reports_zero_not_nan() {
    let seg = segments(&json!({}));
    assert!(seg.iter().all(|s| s["bytes"] == 0));
    assert!(seg.iter().all(|s| s["share"].as_f64() == Some(0.0)), "空帧不能出 NaN");
}

#[test]
fn adopted_skill_writes_real_skill_md() {
    let root = std::env::temp_dir().join(format!("real_growth_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let v = skills::write_absorbed_skill_at(
        &root,
        "月报归档",
        "按月归档乱名文件",
        "1. 看目录\n2. 按月分组",
        Some("工程"),
        None,
    )
    .unwrap();
    assert_eq!(v["created"], "月报归档");
    let md = std::fs::read_to_string(root.join("月报归档").join("SKILL.md")).unwrap();
    assert!(md.contains("name: 月报归档"));
    assert!(md.contains("category: 工程"));
    assert!(md.contains("按月分组"));

    // 并入已有技能：追加而不是新建
    let v2 = skills::write_absorbed_skill_at(
        &root, "补充", "补一段", "先看子目录", None, Some("月报归档"),
    )
    .unwrap();
    assert_eq!(v2["merged_into"], "月报归档");
    let md2 = std::fs::read_to_string(root.join("月报归档").join("SKILL.md")).unwrap();
    assert!(md2.contains("## 补充"), "并入要留小标题，便于回溯");
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn pending_cap_stops_flood_but_keeps_existing() {
    use crate::agent::evolution::MAX_PENDING_PER_SESSION;
    let p = pool().await;
    for i in 0..MAX_PENDING_PER_SESSION {
        let out = evolution::persist_candidates(
            &p, "s1", "", vec![item("skill", &format!("经验{i}"), "工具 write")],
        )
        .await;
        assert_eq!(out.len(), 1, "上限之内逐条入账");
    }
    let extra = evolution::persist_candidates(&p, "s1", "", vec![item("skill", "多余的一条", "工具 write")]).await;
    assert!(extra.is_empty(), "攒到上限后不再往里塞（否则界面会被淹没）");
    assert_eq!(
        evolution::pending(&p, 200).await.unwrap().len(),
        MAX_PENDING_PER_SESSION as usize,
        "已入账的不能被上限误删"
    );
}

/// 「空」和「坏」必须分开：表读不了时，界面该报错，而不是显示"还没有经验"。
#[tokio::test]
async fn db_errors_are_surfaced_not_mistaken_for_empty() {
    let p = pool().await;
    sqlx::query("DROP TABLE evolution_candidates").execute(&p).await.unwrap();
    assert!(evolution::list_by_session(&p, "s1", 10).await.is_err(), "读失败不能当成空列表");
    assert!(evolution::pending(&p, 10).await.is_err());
    assert!(
        evolution::decide(&p, 1, "adopted", "").await.is_err(),
        "写失败不能返回 false——那会被界面说成「已经处理过」"
    );
    assert!(evolution::get(&p, 1).await.is_err());
}

/// 沉淀不能覆盖已有技能：同名再来一条，只能是"追加一段"。
/// 覆盖会把用户写了很久的工作流直接删掉，而沉淀本身只是一条新经验。
#[test]
fn absorb_never_overwrites_an_existing_skill() {
    let root = std::env::temp_dir().join(format!("real_absorb_keep_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    skills::write_absorbed_skill_at(&root, "月报归档", "原描述", "原有正文：先看目录", None, None)
        .unwrap();
    let v = skills::write_absorbed_skill_at(&root, "月报归档", "新描述", "新正文：再按月分组", None, None)
        .unwrap();
    assert_eq!(v["merged_into"], "月报归档", "同名视为并入，不是新建");
    let md = std::fs::read_to_string(root.join("月报归档").join("SKILL.md")).unwrap();
    assert!(md.contains("原有正文"), "旧内容必须还在");
    assert!(md.contains("新正文"), "新一段要追加进去");

    // 同一段再来一次：不重复追加（重试/双击/状态回写失败后的再点都会走到这里）
    let again = skills::write_absorbed_skill_at(&root, "月报归档", "新描述", "新正文：再按月分组", None, None)
        .unwrap();
    assert_eq!(again["already"], true);
    let md2 = std::fs::read_to_string(root.join("月报归档").join("SKILL.md")).unwrap();
    assert_eq!(md2.matches("## 月报归档").count(), 1, "同一段只能出现一次");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn absorb_into_missing_target_still_errors() {
    let root = std::env::temp_dir().join(format!("real_absorb_missing_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let err = skills::write_absorbed_skill_at(&root, "补充", "d", "p", None, Some("不存在的技能"))
        .unwrap_err();
    assert!(format!("{err}").contains("不存在"), "指错了并入目标要明说，而不是偷偷新建");
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn rule_candidates_are_accepted_and_listed_as_rules() {
    let p = pool().await;
    let items = vec![json!({
        "type": "rule", "name": "先给结论", "category": "口径",
        "summary": "回答先给结论再补细节", "evidence": "用户原话「先给结论」",
        "body": "每次回答先给结论，再补必要的细节。",
    })];
    let out = evolution::persist_candidates(&p, "s1", "aluo", items).await;
    assert_eq!(out.len(), 1, "口径型候选也要能入账");
    assert_eq!(out[0]["type"], "rule");
    let listed = evolution::list_by_session(&p, "s1", 10).await.unwrap();
    assert_eq!(listed[0].kind, "rule");
    assert!(listed[0].body.contains("先给结论"), "完整表述要留着，采纳时写进卡");
}
