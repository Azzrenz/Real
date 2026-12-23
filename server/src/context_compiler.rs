//! 本地编译层：把原始上下文编译成"最小有效载荷"的视图 + 成本账本。
//! 云端模型按 token 计费；本地先把材料检索/去重/压缩/判据命中做完，只把结论、证据指针与摘录送给云端。
//!
//! 本层不改写实际 prompt 字节 —— 段序仍由 `context.rs` 的 ADR 0001 管，改字节会破坏前缀缓存。
//! 它做的是：把已装配上下文按最小载荷各段分类量化，记进账本，用来验证「token 花在判断上，而非搬运数据」。
//!
//! 经验（成本 / 口径）：稳定前缀与动态输入分开记，缓存收益才看得见；绝对值以 llm.usage 为准，这里只做相对量化。
//! 经验（账本 / 归因）：编译记录落 events（kind=ctx.compiler），与 ctx.rewrite 同级保留，不随会话清理删除。

use serde_json::{json, Value};
use sqlx::SqlitePool;

const EVENT_KIND: &str = "ctx.compiler";

/// 最小载荷的一段：名字 + 字符数 + 是否稳定（可缓存）。
#[derive(Debug, Clone)]
pub struct Segment {
    pub name: &'static str,
    pub chars: usize,
    pub stable: bool,
}

/// 编译输入：由装配期喂进来的各段口径。
#[derive(Debug, Clone, Default)]
pub struct CompileInput {
    pub stable_prefix_chars: usize,
    pub agent_card_chars: usize,
    pub task_chars: usize,
    pub rubric_ids: Vec<String>,
    /// 证据指针 + 摘录（不传全文）
    pub evidence: Vec<Value>,
    pub open_items_chars: usize,
    pub tool_summary_chars: usize,
    pub verdict: String,
    /// 本地检索命中数（engram / 摘要 / 原文包）
    pub local_hits: usize,
    /// 本地替代的原文字节数（摘录代替全文省下的量）
    pub local_replaced_bytes: usize,
    /// 本地验证拦截次数（云端不必再判断）
    pub local_verified: usize,
}

/// 编译成最小载荷视图：返回结构化 JSON（稳定载荷 + 成本账本）。
pub fn compile_view(input: &CompileInput) -> Value {
    let segments = [
        Segment { name: "stable_prefix", chars: input.stable_prefix_chars, stable: true },
        Segment { name: "agent_card", chars: input.agent_card_chars, stable: true },
        Segment { name: "task", chars: input.task_chars, stable: false },
        Segment { name: "open_items", chars: input.open_items_chars, stable: false },
        Segment { name: "tool_summary", chars: input.tool_summary_chars, stable: false },
        Segment { name: "evidence", chars: evidence_chars(&input.evidence), stable: false },
    ];
    let stable_chars: usize = segments.iter().filter(|s| s.stable).map(|s| s.chars).sum();
    let dynamic_chars: usize = segments.iter().filter(|s| !s.stable).map(|s| s.chars).sum();
    let payload_chars: usize = segments.iter().map(|s| s.chars).sum();
    let seg_json: Vec<Value> = segments
        .iter()
        .map(|s| json!({"name": s.name, "chars": s.chars, "stable": s.stable}))
        .collect();

    json!({
        "payload": {
            "stable_prefix_chars": input.stable_prefix_chars,
            "agent_card_chars": input.agent_card_chars,
            "task_chars": input.task_chars,
            "rubric_ids": input.rubric_ids,
            "evidence": input.evidence,
            "open_items_chars": input.open_items_chars,
            "tool_summary_chars": input.tool_summary_chars,
            "verdict": input.verdict,
        },
        "ledger": {
            "stable_chars": stable_chars,
            "dynamic_chars": dynamic_chars,
            "payload_chars": payload_chars,
            "stable_ratio": ratio(stable_chars, payload_chars),
            "local_hits": input.local_hits,
            "local_replaced_bytes": input.local_replaced_bytes,
            "local_verified": input.local_verified,
        },
        "segments": seg_json,
    })
}

/// 证据摘录字符数（只算 excerpt，指针路径不算进 token）。
fn evidence_chars(evidence: &[Value]) -> usize {
    evidence
        .iter()
        .filter_map(|e| e.get("excerpt").and_then(|v| v.as_str()))
        .map(|s| s.chars().count())
        .sum()
}

fn ratio(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        ((part as f64 / total as f64) * 1000.0).round() / 10.0
    }
}

/// 落账：把编译账本写进 events（与 ctx.rewrite 同级，清理策略保留）。
pub async fn record(pool: &SqlitePool, session_id: &str, view: &Value) {
    let ledger = &view["ledger"];
    let payload = json!({
        "phase": "compile",
        "stable_chars": ledger["stable_chars"],
        "dynamic_chars": ledger["dynamic_chars"],
        "payload_chars": ledger["payload_chars"],
        "stable_ratio": ledger["stable_ratio"],
        "local_hits": ledger["local_hits"],
        "local_replaced_bytes": ledger["local_replaced_bytes"],
        "local_verified": ledger["local_verified"],
    });
    let _ = crate::db::repos::insert_event(pool, session_id, EVENT_KIND, &payload).await;
}

/// 体检：近 30 条编译记录的账本均值（给 cockpit）。
pub async fn stats_json(pool: &SqlitePool) -> Value {
    #[derive(sqlx::FromRow)]
    struct Row {
        s: f64,
        d: f64,
        r: f64,
        hits: f64,
        replaced: f64,
        verified: f64,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT \
           COALESCE(AVG(CAST(json_extract(payload_json,'$.stable_chars') AS REAL)),0) AS s, \
           COALESCE(AVG(CAST(json_extract(payload_json,'$.dynamic_chars') AS REAL)),0) AS d, \
           COALESCE(AVG(CAST(json_extract(payload_json,'$.stable_ratio') AS REAL)),0) AS r, \
           COALESCE(AVG(CAST(json_extract(payload_json,'$.local_hits') AS REAL)),0) AS hits, \
           COALESCE(AVG(CAST(json_extract(payload_json,'$.local_replaced_bytes') AS REAL)),0) AS replaced, \
           COALESCE(AVG(CAST(json_extract(payload_json,'$.local_verified') AS REAL)),0) AS verified \
         FROM (SELECT payload_json FROM events WHERE kind = 'ctx.compiler' ORDER BY id DESC LIMIT 30)",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE kind = 'ctx.compiler'")
        .fetch_one(pool)
        .await
        .unwrap_or(0);
    let avg = rows.first();
    json!({
        "records": total,
        "avg_stable_chars": avg.map(|r| r.s.round() as i64).unwrap_or(0),
        "avg_dynamic_chars": avg.map(|r| r.d.round() as i64).unwrap_or(0),
        "avg_stable_ratio": avg.map(|r| (r.r * 10.0).round() / 10.0).unwrap_or(0.0),
        "avg_local_hits": avg.map(|r| (r.hits * 10.0).round() / 10.0).unwrap_or(0.0),
        "avg_replaced_bytes": avg.map(|r| r.replaced.round() as i64).unwrap_or(0),
        "avg_local_verified": avg.map(|r| (r.verified * 10.0).round() / 10.0).unwrap_or(0.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_view_splits_stable_and_dynamic() {
        let input = CompileInput {
            stable_prefix_chars: 8000,
            agent_card_chars: 1200,
            task_chars: 300,
            rubric_ids: vec!["r1".into(), "r2".into()],
            evidence: vec![json!({"excerpt": "证据摘录一二三"})],
            open_items_chars: 100,
            tool_summary_chars: 200,
            verdict: "ship".into(),
            local_hits: 4,
            local_replaced_bytes: 9000,
            local_verified: 2,
        };
        let v = compile_view(&input);
        assert_eq!(v["ledger"]["stable_chars"], 9200);
        assert_eq!(v["ledger"]["dynamic_chars"], 300 + 100 + 200 + 7);
        assert_eq!(v["ledger"]["local_replaced_bytes"], 9000);
        assert_eq!(v["payload"]["rubric_ids"].as_array().unwrap().len(), 2);
        assert!(v["ledger"]["stable_ratio"].as_f64().unwrap() > 90.0);
    }

    #[test]
    fn empty_input_has_zero_ratio() {
        let v = compile_view(&CompileInput::default());
        assert_eq!(v["ledger"]["stable_ratio"], 0.0);
    }

    #[tokio::test]
    async fn record_and_stats_roundtrip() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let sid = crate::db::repos::create_session(&pool, "cc", "cc").await.unwrap().id;
        let input = CompileInput {
            stable_prefix_chars: 5000,
            task_chars: 500,
            local_hits: 3,
            local_replaced_bytes: 4200,
            local_verified: 1,
            ..Default::default()
        };
        record(&pool, &sid, &compile_view(&input)).await;
        let st = stats_json(&pool).await;
        assert_eq!(st["records"], 1);
        assert_eq!(st["avg_stable_chars"], 5000);
        assert_eq!(st["avg_local_hits"], 3.0);
    }
}
