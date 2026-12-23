//! 评价体系：把「对标手册的功能语义 + 实战经验 + 做事方法」编成可检索的判据表。
//!
//! 数据源 `D:\RealData\eval\rubric.jsonl`（由 scripts/engram/make_eval_rubric.py 生成）：
//! - cubase15：一章一条，标的是功能语义真值（章内二级节 + 原书落点）
//! - experience：一条经验一判据（做什么 / 不要做 / 怎么验）
//! - workflow：一类事一套做法（步骤 + 注意 + 验证）
//!
//! 本模块只做确定性的两件事：按当前任务检索相关判据；拿证据文本算覆盖分。
//! 判断仍归模型——分数只回答「哪些维度还没有证据」，不回答「方案好不好」。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, OnceLock, RwLock};

const RUBRIC_PATH: &str = r"D:\RealData\eval\rubric.jsonl";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Item {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub criteria: String,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default)]
    pub verify: String,
    #[serde(default)]
    pub weight: f32,
    #[serde(default)]
    pub ref_: String,
    /// 一条经验可落在多个场景（daw / coding / shell / debug / ui / agent ...），不绑死单个领域。
    #[serde(default)]
    pub scenarios: Vec<String>,
}

fn signature() -> u64 {
    let md = std::fs::metadata(RUBRIC_PATH).ok();
    let len = md.as_ref().map(|m| m.len()).unwrap_or(0);
    let ns = md
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    (len as u64).rotate_left(17) ^ (ns as u64)
}

fn load() -> Vec<Item> {
    let Ok(raw) = std::fs::read_to_string(RUBRIC_PATH) else {
        return Vec::new();
    };
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<Item>(l).ok())
        .collect()
}

/// 数据文件变化时自动重载（改 jsonl 不用重启后端）。
pub fn items() -> Arc<Vec<Item>> {
    static T: OnceLock<RwLock<(u64, Arc<Vec<Item>>)>> = OnceLock::new();
    let cell = T.get_or_init(|| RwLock::new((signature(), Arc::new(load()))));
    let sig = signature();
    if let Ok(r) = cell.read() {
        if r.0 == sig {
            return r.1.clone();
        }
    }
    let mut w = cell.write().unwrap_or_else(|e| e.into_inner());
    if w.0 != sig {
        let fresh = Arc::new(load());
        tracing::info!(items = fresh.len(), "评价体系：rubric 已热重载");
        *w = (sig, fresh);
    }
    w.1.clone()
}

fn bigrams(s: &str) -> HashSet<String> {
    crate::agent::memory::turn_workflow::bigrams(s)
}

fn source_bonus(src: &str) -> f32 {
    match src {
        "cubase15" => 0.35,
        "workflow" => 0.2,
        _ => 0.0,
    }
}

pub fn criteria_for_scenario(goal: &str, scenario: &str, k: usize) -> Vec<(f32, usize)> {
    let t = items();
    if t.is_empty() || goal.trim().is_empty() {
        return Vec::new();
    }
    let g = bigrams(goal);
    let gl = goal.to_lowercase();
    let sc = scenario.trim().to_lowercase();
    let mut out = Vec::new();
    for (i, it) in t.iter().enumerate() {
        let ib = bigrams(&it.keywords.join(" "));
        if ib.is_empty() && g.is_empty() {
            continue;
        }
        let ov = g.iter().filter(|x| ib.contains(*x)).count();
        let ratio = ov as f32 / g.len().max(1) as f32;
        let exact = it
            .keywords
            .iter()
            .any(|w| w.trim().len() >= 2 && gl.contains(&w.trim().to_lowercase()));
        let title_hit = it.title.len() >= 2 && gl.contains(&it.title.to_lowercase());
        if !exact && !title_hit && ratio < 0.12 {
            continue;
        }
        // 同一条经验多场景复用：场景精确命中加权，通用场景始终兜底。
        let scene = if !sc.is_empty() && it.scenarios.iter().any(|x| x.eq_ignore_ascii_case(&sc)) {
            1.0
        } else if it.scenarios.iter().any(|x| x.eq_ignore_ascii_case("general")) {
            0.2
        } else {
            0.0
        };
        let score = (if exact { 2.0 } else { 0.0 })
            + (if title_hit { 1.5 } else { 0.0 })
            + ratio * 3.0
            + source_bonus(&it.source)
            + scene;
        out.push((score, i));
    }
    // 经验（稳定）：浮点排序必须有确定的 tie-break，否则同一目标多次注入顺序抖动，破坏前缀缓存。
    out.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.1.cmp(&b.1))
    });
    out.truncate(k);
    out
}

fn clip(s: &str, n: usize) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= n {
        s
    } else {
        let mut o: String = s.chars().take(n).collect();
        o.push('…');
        o
    }
}

/// 注入候选：一行一条判据，带验证方式。预算由调用方给。
pub fn format_block(goal: &str, k: usize, budget: usize) -> String {
    format_block_scenario(goal, "", k, budget)
}

pub fn format_block_scenario(goal: &str, scenario: &str, k: usize, budget: usize) -> String {
    let t = items();
    let mut out = String::new();
    for (_, i) in criteria_for_scenario(goal, scenario, k) {
        let it = &t[i];
        let line = format!(
            "- [{}] {}：{}（验：{}）",
            it.id,
            clip(&it.title, 24),
            clip(&it.criteria, 90),
            clip(if it.verify.is_empty() { &it.criteria } else { &it.verify }, 50)
        );
        if out.chars().count() + line.chars().count() + 1 > budget {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line);
    }
    if out.is_empty() {
        String::new()
    } else {
        format!("【评价体系 · 本次任务应覆盖的判据】\n{out}")
    }
}

/// 拿证据文本做确定性覆盖判定：命中关键词或落点路径 = 有证据，否则只是待验。
pub fn report_scenario(goal: &str, scenario: &str, evidence: &str, k: usize) -> Value {
    let t = items();
    let picked = criteria_for_scenario(goal, scenario, k);
    let ev = evidence.to_lowercase();
    let mut rows = Vec::new();
    let mut got = 0.0f32;
    let mut total = 0.0f32;
    for (score, i) in picked {
        let it = &t[i];
        let w = if it.weight <= 0.0 { 1.0 } else { it.weight };
        total += w;
        let mut proof: Vec<String> = Vec::new();
        for kw in &it.keywords {
            let kk = kw.trim().to_lowercase();
            if kk.chars().count() >= 2 && ev.contains(&kk) {
                proof.push(kw.trim().to_string());
                break;
            }
        }
        if proof.is_empty() {
            for p in &it.targets {
                let leaf = p.rsplit('/').next().unwrap_or(p).trim().to_lowercase();
                if leaf.chars().count() >= 3 && ev.contains(&leaf) {
                    proof.push(p.clone());
                    break;
                }
            }
        }
        let ok = !proof.is_empty();
        if ok {
            got += w;
        }
        rows.push(json!({
            "id": it.id,
            "source": it.source,
            "title": it.title,
            "status": if ok { "verified" } else { "pending" },
            "weight": w,
            "score": (score * 100.0).round() / 100.0,
            "criteria": clip(&it.criteria, 220),
            "verify": clip(&it.verify, 160),
            "targets": it.targets,
            "scenarios": it.scenarios,
            "evidence": proof,
            "ref": it.ref_,
        }));
    }
    let ratio = if total == 0.0 { 0.0 } else { got / total };
    let verdict = if total == 0.0 {
        "no_criteria"
    } else if ratio >= 0.8 {
        "ship"
    } else if ratio >= 0.5 {
        "needs_work"
    } else {
        "blocking"
    };
    json!({
        "goal": goal,
        "verdict": verdict,
        "coverage": (ratio * 100.0).round() / 100.0,
        "verified": got,
        "total_weight": total,
        "items": rows,
        "note": "判据只说明哪些维度有证据；good/bad 仍由模型逐条自评。evidence 请写命令输出、测试结果或对拍数值。",
    })
}

/// 从任务原话推断场景（一条经验多场景，按优先级命中；判据仍以目标语义为准）。
pub fn detect_scenario(goal: &str) -> &'static str {
    let g = goal.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| g.contains(*w));
    if has(&["cubase", "daw", "asio", "vst", "混音", "轨道", "录音", "midi", "推子", "音频", "foas", "eos", "clef"]) {
        "daw"
    } else if has(&[".bat", "批处理", "crlf", "命令行", "端口", "ps1", "编码", "乱码"]) {
        "shell"
    } else if has(&["界面", "样式", "css", "布局", "ui", "前端", "间距", "字阶", "颜色"]) {
        "ui"
    } else if has(&["sqlite", "数据库", "迁移", "sqlx", "migration", "表"]) {
        "database"
    } else if has(&["检索", "召回", "记忆", "摘要", "rubric", "评价", "判据", "agent"]) {
        "agent"
    } else if has(&["报错", "调试", "失败", "排查", "修", "bug", "错误"]) {
        "debug"
    } else if has(&["rust", "cargo", "编译", "tsc", "build", "测试", "test"]) {
        "coding"
    } else {
        "general"
    }
}

/// 确定性验证门：从证据文本里找「实跑通过」的痕迹。
/// 视频验证器的本地版：分数只是信号之一，最终判断仍归模型/人。
fn gate_hits(evidence: &str, scenario: &str) -> Vec<(&'static str, bool)> {
    let e = evidence.to_lowercase();
    let generic = [
        ("cargo check 0 错 0 警", e.contains("cargo check") && e.contains("0 错") && e.contains("0 警")),
        ("tsc 0 错", e.contains("tsc") && e.contains("0 错")),
        ("vite build 通过", e.contains("vite build") && (e.contains("built in") || e.contains("通过"))),
        ("guard 通过", e.contains("guard") && (e.contains("通过") || e.contains("passed"))),
        ("测试通过", e.contains("test result: ok") || e.contains("passed") || e.contains("通过")),
        ("实跑证据", e.contains("http") || e.contains("端口") || e.contains("监听") || e.contains("addr=")),
    ];
    let mut out: Vec<(&'static str, bool)> = generic.to_vec();
    if scenario.eq_ignore_ascii_case("daw") || scenario.eq_ignore_ascii_case("audio") {
        out.push(("对拍门禁", e.contains("uif_audit") || e.contains("像素") || e.contains("对拍")));
        out.push(("引擎测试", e.contains("cargo test") && e.contains("passed")));
    }
    out
}

/// 统一入口：检索命中的原始经验卡 + 判据覆盖 + 本地模型结论，一次返回。
/// 模型不再自己猜用哪个系统；`recall_experience` 与 `evaluate` 共用这一条链。
pub async fn unified(goal: &str, scenario: &str, evidence: &str, k: usize) -> Value {
    let sc = if scenario.trim().is_empty() { detect_scenario(goal) } else { scenario.trim() };
    let mut out = report_scenario(goal, sc, evidence, k);
    enrich(&mut out, goal, sc, evidence).await;
    out
}

/// 把检索经验与本地模型结论挂到任一评价结果上（reward / report 共用）。
pub async fn enrich(out: &mut Value, goal: &str, scenario: &str, evidence: &str) {
    if let Some((text, ids)) = crate::agent::memory::engram::lookup_with_cards(goal).await {
        if let Some(obj) = out.as_object_mut() {
            let rubric_ids = rubric_ids_for_cards(&ids);
            obj.insert(
                "retrieval".to_string(),
                json!({
                    "via": "engram",
                    "text": text,
                    "card_ids": ids,
                    "rubric_ids": rubric_ids,
                }),
            );
        }
    }
    if let Some(lv) = local_verifier(goal, scenario, evidence).await {
        if let Some(obj) = out.as_object_mut() {
            obj.insert("local_verifier".to_string(), lv);
        }
    }
}

/// 从经验卡正文里解析 `[经验提醒 #card_id]`，映射到统一判据 ID。
pub fn rubric_ids_from_text(text: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("[经验提醒 #") {
        let s = &rest[i + "[经验提醒 #".len()..];
        if let Some(e) = s.find(']') {
            let id = s[..e].trim();
            if !id.is_empty() && !ids.contains(&id.to_string()) {
                ids.push(id.to_string());
            }
            rest = &s[e + 1..];
        } else {
            break;
        }
    }
    rubric_ids_for_cards(&ids)
}

fn rubric_ids_for_cards(ids: &[String]) -> Vec<String> {
    let t = items();
    let mut out = Vec::new();
    for id in ids {
        let candidates = [
            format!("exp:{id}"),
            format!("corr:{id}"),
            format!("wf:{}", id.trim_start_matches("wb:")),
        ];
        for c in candidates {
            if t.iter().any(|x| x.id == c) && !out.contains(&c) {
                out.push(c);
                break;
            }
        }
    }
    out
}

/// 奖励信号：覆盖 0.5 + 验证门 0.3 + 回合结果 0.2。
/// 经验（奖励 / 防作弊）：只认证据文本里的实跑痕迹，不把「看起来对了」当通过；
/// 门未命中一律 0，宁可低估也不能把错误经验训进模型。
pub fn reward(goal: &str, scenario: &str, evidence: &str, outcome: bool, k: usize) -> Value {
    let rep = report_scenario(goal, scenario, evidence, k);
    let coverage = rep["coverage"].as_f64().unwrap_or(0.0) / 100.0;
    let gates = gate_hits(evidence, scenario);
    let passed = gates.iter().filter(|(_, ok)| *ok).count();
    let gate_rate = if gates.is_empty() { 0.0 } else { passed as f64 / gates.len() as f64 };
    let outcome_v = if outcome { 1.0 } else { 0.0 };
    let total = 0.5 * coverage + 0.3 * gate_rate + 0.2 * outcome_v;
    json!({
        "goal": goal,
        "scenario": scenario,
        "outcome": outcome,
        "coverage": (coverage * 100.0).round() / 100.0,
        "gates": gates.iter().map(|(n, ok)| json!({"name": n, "pass": ok})).collect::<Vec<_>>(),
        "gate_pass": passed,
        "gate_total": gates.len(),
        "reward": (total * 1000.0).round() / 1000.0,
        "verdict": rep["verdict"],
        "rubric": rep["items"],
    })
}

/// 本地验证器（后训练小模型）可选调用：命中则返回结构化结论；离线/超时静默降级为确定性判据。
/// 经验（降级 / 成本）：默认关闭，避免每轮多一次 HTTP；仅在显式 evaluate 且 `REAL_LOCAL_VERIFIER=1` 时调用。
pub async fn local_verifier(goal: &str, scenario: &str, evidence: &str) -> Option<Value> {
    if !matches!(
        std::env::var("REAL_LOCAL_VERIFIER").ok().as_deref(),
        Some("1") | Some("on") | Some("true")
    ) {
        return None;
    }
    let url = std::env::var("REAL_VERIFIER_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8091/verify".to_string());
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
        .ok()?;
    let resp = client
        .post(&url)
        .json(&json!({"goal": goal, "scenario": scenario, "evidence": evidence}))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let verdict = v.get("verdict")?.as_str()?;
    if !matches!(verdict, "ship" | "needs_work" | "blocking") {
        return None;
    }
    Some(json!({
        "verdict": verdict,
        "rubric_ids": v.get("rubric_ids").cloned().unwrap_or(json!([])),
        "reason": v.get("reason").and_then(|x| x.as_str()).unwrap_or(""),
        "via": "local-verifier",
    }))
}

/// 执行轨迹落盘：目标 / 场景 / 判据 / 证据 / 奖励 / 结果 —— 后训练数据的最小单元。
/// 经验（轨迹 / 可重放）：一行一条、追加写、坏行跳过；文件超限自动轮转，避免无限增长。
pub fn record_trajectory(
    session_id: &str,
    goal: &str,
    scenario: &str,
    evidence: &str,
    outcome: bool,
    k: usize,
) {
    let path = std::env::var("REAL_TRAJECTORY_PATH")
        .unwrap_or_else(|_| r"D:\RealData\eval\trajectories.jsonl".to_string());
    let r = reward(goal, scenario, evidence, outcome, k);
    let ids: Vec<String> = r["rubric"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x["id"].as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let row = json!({
        "ts": chrono::Utc::now().to_rfc3339(),
        "session": session_id,
        "goal": clip(goal, 400),
        "scenario": scenario,
        "rubric_ids": ids,
        "verdict": r["verdict"],
        "coverage": r["coverage"],
        "gate_pass": r["gate_pass"],
        "gate_total": r["gate_total"],
        "reward": r["reward"],
        "outcome": outcome,
        "evidence": clip(evidence, 1200),
    });
    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(md) = std::fs::metadata(&path) {
        if md.len() > 20_000_000 {
            let _ = std::fs::rename(&path, format!("{path}.1"));
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = writeln!(f, "{}", row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_when_no_file() {
        // 数据文件缺失时返回空集合，不 panic（环境可移植）
        let r = report_scenario("随便", "", "", 3);
        assert!(r.get("items").and_then(|v| v.as_array()).is_some());
    }

    #[test]
    fn deterministic_order() {
        if items().is_empty() {
            return;
        }
        let a = criteria_for_scenario("录音怎么接上", "", 8);
        let b = criteria_for_scenario("录音怎么接上", "", 8);
        assert_eq!(a, b, "同一目标两次检索顺序必须一致");
        assert!(a.iter().all(|(_, i)| *i < items().len()));
    }

    #[test]
    fn cubase_chapter_matches_daw_goal() {
        if items().is_empty() {
            return;
        }
        let picked = criteria_for_scenario("录音怎么接上", "", 8);
        assert!(
            picked.iter().any(|(_, i)| items()[*i].id == "cb:14"),
            "录音任务应命中手册第 14 章: {:?}",
            picked.iter().map(|(_, i)| items()[*i].id.clone()).collect::<Vec<_>>()
        );
        let r = report_scenario("录音怎么接上", "", "Recording 录音 Record 音量 轨道", 8);
        let rows = r["items"].as_array().unwrap();
        let rec = rows.iter().find(|x| x["id"] == "cb:14").unwrap();
        assert_eq!(rec["status"], "verified", "有手册关键词证据应判为已覆盖");
    }

    #[test]
    fn reward_prefers_verified_evidence() {
        if items().is_empty() {
            return;
        }
        let bad = reward("从零搭建 DAW 项目", "daw", "不知道", false, 5);
        let good = reward(
            "从零搭建 DAW 项目", "daw",
            "MISSION ADR 最小闭环 手册 门禁 cargo check 0 错 0 警 test result: ok",
            true, 5,
        );
        let a = bad["reward"].as_f64().unwrap_or(0.0);
        let b = good["reward"].as_f64().unwrap_or(0.0);
        assert!(b > a, "有证据+实跑通过应拿到更高奖励: {a} -> {b}");
    }

    #[test]
    fn scenario_tags_loaded() {
        if items().is_empty() {
            return;
        }
        assert!(items().iter().any(|x| x.scenarios.iter().any(|s| s == "daw")));
        assert!(items().iter().any(|x| x.scenarios.iter().any(|s| s == "coding")));
    }

    #[test]
    fn evidence_changes_status() {
        if items().is_empty() {
            return;
        }
        let goal = "从零搭建 DAW 项目";
        let a = report_scenario(goal, "", "完全没有任何证据", 5);
        let b = report_scenario(goal, "", "MISSION ADR 最小闭环 门禁 手册 提交", 5);
        let ca = a["coverage"].as_f64().unwrap_or(0.0);
        let cb = b["coverage"].as_f64().unwrap_or(0.0);
        assert!(cb >= ca, "有证据的覆盖不应下降: {ca} -> {cb}");
    }
}
