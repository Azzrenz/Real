//! 设计记忆外核的测试（独立内存库 + 临时工作区，跑完整迁移）
use super::*;

async fn pool() -> SqlitePool {
    let p = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::migrate!("./migrations").run(&p).await.unwrap();
    p
}

fn tmp_ws(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("exo_{tag}_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn validation_blocks_vague_and_unproven_cards() {
    assert!(validate("卡片间距一律 16px，不用 13px", "用户说 13px 太挤", "数据卡片列表", "第 12 轮原话").is_ok());
    assert!(validate("我觉得这样更好看", "说不上来", "所有页面", "无").is_err(), "主观词 + 无理由必须拦");
    assert!(validate("短", "理由", "条件", "证据").is_err());
    assert!(validate("间距统一 16px", "", "条件", "证据").is_err(), "没理由不许入库");
    assert!(validate("间距统一 16px", "理由", "", "证据").is_err(), "没适用条件不许入库");
    assert!(validate("间距统一 16px", "理由", "条件", "").is_err(), "没证据不许入库");
    let long = "间距统一 16px".repeat(40);
    assert!(validate(&long, "理由", "条件", "证据").is_err());
}

#[test]
fn derived_key_is_stable_and_ascii() {
    let a = derive_key("卡片间距一律 16px");
    let b = derive_key("卡片间距一律 16px");
    assert_eq!(a, b);
    assert!(a.is_ascii(), "key 必须 ASCII（要落在文件/日志/URL 里）");
    assert!(a.starts_with("16px-"), "能看懂的 ASCII 前缀应保留：{a}");
    assert_ne!(a, derive_key("卡片间距一律 24px"));
}

#[tokio::test]
async fn upsert_overrides_and_keeps_history() {
    let p = pool().await;
    let ws = tmp_ws("upsert");
    let w = ws.to_string_lossy().to_string();
    let key = "spacing-card";
    let c = upsert(&p, &w, "s1", key, "卡片间距一律 16px", "用户嫌 13px 太挤", "数据卡片列表", "表格内不允许", "第 12 轮原话")
        .await
        .unwrap();
    assert_eq!(c.status, "active");
    assert_eq!(c.rule, "卡片间距一律 16px");
    assert!(ws.join(MIRROR_FILE).exists(), "写入后必须重建人可读镜像");
    let md = std::fs::read_to_string(ws.join(MIRROR_FILE)).unwrap();
    assert!(md.contains("卡片间距一律 16px"));

    let c2 = upsert(&p, &w, "s1", key, "卡片间距一律 24px", "大屏下 16px 仍显拥挤", "大屏数据卡片", "", "第 20 轮原话")
        .await
        .unwrap();
    assert_eq!(c2.rule, "卡片间距一律 24px");
    let row = sqlx::query("SELECT history FROM design_cards WHERE workspace=?1 AND key=?2")
        .bind(&w).bind(key).fetch_one(&p).await.unwrap();
    let hist = row.try_get::<String, _>("history").unwrap();
    assert!(hist.contains("16px"), "被覆盖的旧判决必须留痕：{hist}");
    assert_eq!(list_active(&p, &w, 10).await.unwrap().len(), 1, "覆盖不是新增");
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn search_scores_and_supersede_hides() {
    let p = pool().await;
    let ws = tmp_ws("search");
    let w = ws.to_string_lossy().to_string();
    upsert(&p, &w, "s", "spacing", "卡片间距一律 16px", "嫌 13px 太挤", "数据卡片列表", "", "第 1 轮").await.unwrap();
    upsert(&p, &w, "s", "color", "强调色只用主蓝一处", "两处强调会分散焦点", "所有页面", "图表系列色不算", "第 2 轮").await.unwrap();
    let hits = search(&p, &w, "间距", 10).await.unwrap();
    assert_eq!(hits.len(), 1, "只应命中间距卡：{hits:?}");
    assert_eq!(hits[0].key, "spacing");
    assert_eq!(search(&p, &w, "", 10).await.unwrap().len(), 2);
    assert!(search(&p, &w, "完全不相关", 10).await.unwrap().is_empty());

    assert!(supersede(&p, &w, "spacing", "用户改口要 24px").await.unwrap());
    assert!(!supersede(&p, &w, "spacing", "重复作废").await.unwrap(), "已作废的不能二次作废");
    assert_eq!(list_active(&p, &w, 10).await.unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn distill_surfaces_rejections_with_evidence() {
    let p = pool().await;
    let ws = tmp_ws("distill");
    let w = ws.to_string_lossy().to_string();
    let s = crate::db::repos::create_session(&p, "t", "t").await.unwrap();
    let samples = [
        ("user", "这个卡片列表不要 13px 间距，太挤了，改成 16px"),
        ("assistant", "已按 16px 调整卡片间距与内边距"),
        ("user", "这个版本就定稿，保留 16px 间距和主蓝按钮"),
        ("assistant", "随便聊点别的，没有设计信号"),
    ];
    for (i, (role, text)) in samples.iter().enumerate() {
        sqlx::query("INSERT INTO messages (id, session_id, role, content, item_json, created_at) VALUES (?1,?2,?3,?4,NULL,?5)")
            .bind(format!("m{i}"))
            .bind(&s.id)
            .bind(*role)
            .bind(*text)
            .bind(format!("2026-11-08T10:00:{:02}", i))
            .execute(&p).await.unwrap();
    }
    let v = distill(&p, &w, &s.id, 20).await.unwrap();
    assert_eq!(v["scanned_messages"].as_u64(), Some(4));
    let sig = v["signals"].as_array().unwrap();
    assert!(!sig.is_empty(), "应提炼出设计信号");
    assert!(sig.iter().any(|x| x["kind"] == "accept"), "定稿信号必须出现：{v}");
    assert!(sig.iter().all(|x| x["evidence"].as_str().unwrap_or("").contains("轮")), "每条信号都要带轮次证据");
    assert!(sig.len() <= 9, "素材包最多 9 条");
    let _ = std::fs::remove_dir_all(&ws);
}

#[tokio::test]
async fn prompt_block_is_compact_and_injection_does_not_inflate_hits() {
    let p = pool().await;
    let ws = tmp_ws("prompt");
    let w = ws.to_string_lossy().to_string();
    upsert(&p, &w, "s", "k", "卡片间距一律 16px", "嫌 13px 太挤", "数据卡片列表", "", "第 1 轮").await.unwrap();
    let block = render_for_prompt(&p, &w, 8).await;
    assert!(block.contains("项目设计判决"), "缺少块头：{block}");
    assert!(block.contains("卡片间距一律 16px"));
    assert!(block.chars().count() < 1200, "注入块要紧凑：{} 字", block.chars().count());
    render_for_prompt(&p, &w, 8).await;
    let c = get(&p, &w, "k").await.unwrap().unwrap();
    assert_eq!(c.hits, 0, "每轮自动注入不能算成检索命中，否则卫生判定失效");
    let _ = std::fs::remove_dir_all(&ws);
}
