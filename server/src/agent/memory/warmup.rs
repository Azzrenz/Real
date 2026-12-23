//! 原文包热缓存：进程内全局 LRU，缓存 spill 原文包展平文本。
//! 预取用当轮线索（输入 + 未决 + 命中文本）预测要读的包，提前搬到 RAM；search_history 读回先查缓存。
//! 预取只入缓存，不注入 prompt —— 注入会改 memory_ctx、破坏前缀缓存并放大噪声。
//!
//! 经验（缓存 / 有界）：单包与总条目都设上限，坏 JSON 跳过；LRU 淘汰靠单调序号，无随机、无新依赖。
//! 经验（观测 / 对账）：warm_hits / disk_reads / prefetch_ms 全记账，用来验证预取是否真减少磁盘读。

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const DEFAULT_CAP: usize = 128;
const DEFAULT_TOP_N: usize = 3;
const MAX_PACKS: usize = 300;
const MAX_PACK_BYTES: u64 = 1_500_000;

#[derive(Clone, Debug)]
struct WarmEntry {
    text: String,
    seq: u64,
    hits: u64,
}

#[derive(Default)]
struct WarmState {
    entries: HashMap<String, WarmEntry>,
    seq: u64,
    warm_hits: u64,
    disk_reads: u64,
    prefetches: u64,
    prefetch_ms: u64,
    read_ms: u64,
}

static WARM: OnceLock<Mutex<WarmState>> = OnceLock::new();

fn state() -> &'static Mutex<WarmState> {
    WARM.get_or_init(|| Mutex::new(WarmState::default()))
}

/// 开关：`REAL_MEMORY_WARMUP=0` 关闭预取与缓存（退回纯磁盘读）。
pub fn enabled() -> bool {
    !matches!(
        std::env::var("REAL_MEMORY_WARMUP").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

fn cap() -> usize {
    std::env::var("REAL_WARMUP_CAP")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|v| *v >= 8)
        .unwrap_or(DEFAULT_CAP)
}

fn top_n() -> usize {
    std::env::var("REAL_WARMUP_TOP_N")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|v| *v >= 1 && *v <= 10)
        .unwrap_or(DEFAULT_TOP_N)
}

fn bigrams(text: &str) -> HashSet<String> {
    crate::agent::memory::turn_workflow::bigrams(text)
}

/// 展平原文包为打分文本（只要正文，不含 tool 细节）。
fn flatten(v: &Value, out: &mut String) {
    match v {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(a) => {
            for x in a {
                flatten(x, out);
            }
        }
        Value::Object(o) => {
            if let Some(c) = o.get("content") {
                flatten(c, out);
            }
            if let Some(t) = o.get("text").and_then(|x| x.as_str()) {
                out.push_str(t);
                out.push('\n');
            }
        }
        _ => {}
    }
}

fn put_locked(s: &mut WarmState, key: String, text: String) {
    if let Some(e) = s.entries.get_mut(&key) {
        e.text = text;
        e.seq = s.seq;
        s.seq += 1;
        return;
    }
    s.seq += 1;
    s.entries.insert(key, WarmEntry { text, seq: s.seq, hits: 0 });
    let cap = cap();
    while s.entries.len() > cap {
        let victim = s
            .entries
            .iter()
            .min_by_key(|(_, e)| e.seq)
            .map(|(k, _)| k.clone());
        match victim {
            Some(k) => {
                s.entries.remove(&k);
            }
            None => break,
        }
    }
}

/// 读回：命中返回缓存文本并记 warm_hit；未命中记 disk_read（由调用方回源后 [`put`]）。
pub fn lookup(key: &str) -> Option<String> {
    if !enabled() {
        return None;
    }
    if let Ok(mut s) = state().lock() {
        let seq = s.seq;
        let hit = s.entries.get_mut(key).map(|e| {
            e.seq = seq;
            e.hits += 1;
            e.text.clone()
        });
        if let Some(text) = hit {
            s.seq = seq + 1;
            s.warm_hits += 1;
            return Some(text);
        }
        s.disk_reads += 1;
    }
    None
}

/// 回源后写入缓存（search_history 读盘成功时调用）。
pub fn put(key: String, text: String) {
    if !enabled() {
        return;
    }
    if let Ok(mut s) = state().lock() {
        put_locked(&mut s, key, text);
    }
}

/// 记一次回源读耗时（毫秒）。
pub fn record_read_ms(ms: u64) {
    if let Ok(mut s) = state().lock() {
        s.read_ms += ms;
    }
}

/// 预取：扫描本会话原文包，按线索 2-gram 覆盖取 top-N 入缓存。返回预热条数。
/// `n` 由自适应层给（条数）；纯本地、同步；调用方应在 spawn_blocking 里跑，避免阻塞运行时。
pub fn prefetch(session_id: &str, hints: &[String], n: usize) -> usize {
    if !enabled() || hints.is_empty() || session_id.is_empty() {
        return 0;
    }
    let n = n.clamp(1, 10);
    let mut qbg = HashSet::new();
    for h in hints {
        if h.trim().is_empty() {
            continue;
        }
        qbg.extend(bigrams(h));
    }
    if qbg.is_empty() {
        return 0;
    }
    let t0 = Instant::now();
    let dir = crate::mcp::spill::spill_dir(session_id);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return 0;
    };
    let mut files: Vec<(String, std::path::PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("turn-") && name.ends_with(".json") {
                Some((name, e.path()))
            } else {
                None
            }
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files.truncate(MAX_PACKS);

    let mut scored: Vec<(usize, String, String)> = Vec::new();
    for (_, path) in files {
        if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > MAX_PACK_BYTES {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let mut text = String::new();
        if let Some(items) = v.get("items") {
            flatten(items, &mut text);
        } else {
            flatten(&v, &mut text);
        }
        if text.trim().is_empty() {
            continue;
        }
        let dg = bigrams(&text);
        let score = qbg.iter().filter(|g| dg.contains(*g)).count();
        if score == 0 {
            continue;
        }
        scored.push((score, path.display().to_string(), text));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let picked = scored.into_iter().take(n).collect::<Vec<_>>();
    let n = picked.len();
    if let Ok(mut s) = state().lock() {
        for (_, key, text) in picked {
            put_locked(&mut s, key, text);
            s.prefetches += 1;
        }
        s.prefetch_ms += t0.elapsed().as_millis() as u64;
    }
    n
}

/// 命中率百分比（0..100）供自适应层读取；无数据返回 0（不臆测）。
pub fn hit_rate() -> f64 {
    match state().lock() {
        Ok(s) => {
            let total = s.warm_hits + s.disk_reads;
            if total == 0 {
                0.0
            } else {
                (s.warm_hits as f64 / total as f64) * 100.0
            }
        }
        Err(_) => 0.0,
    }
}

/// 体检状态：给 cockpit /api/memory/stats。
pub fn status_json() -> Value {
    match state().lock() {
        Ok(s) => {
            let total = s.warm_hits + s.disk_reads;
            let hit_rate = if total > 0 {
                ((s.warm_hits as f64 / total as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            serde_json::json!({
                "enabled": enabled(),
                "entries": s.entries.len(),
                "cap": cap(),
                "top_n": top_n(),
                "warm_hits": s.warm_hits,
                "disk_reads": s.disk_reads,
                "hit_rate": hit_rate,
                "prefetches": s.prefetches,
                "prefetch_ms": s.prefetch_ms,
                "read_ms": s.read_ms,
            })
        }
        Err(_) => serde_json::json!({ "enabled": enabled(), "entries": 0, "cap": cap() }),
    }
}

/// 仅测试用：清空缓存与统计（避免测试间互相污染）。
#[cfg(test)]
fn reset_for_test() {
    if let Ok(mut s) = state().lock() {
        *s = WarmState::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 全局缓存跨测试共享：用串行锁避免 reset 互相踩踏
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn lookup_hit_then_miss_accounting() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_for_test();
        put("pack-a".into(), "文本A".into());
        assert_eq!(lookup("pack-a").as_deref(), Some("文本A"));
        assert!(lookup("pack-b").is_none());
        let s = state().lock().unwrap();
        assert_eq!(s.warm_hits, 1);
        assert_eq!(s.disk_reads, 1);
    }

    #[test]
    fn lru_evicts_oldest_when_over_cap() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_for_test();
        // 直接灌进 state 绕过 env cap（测试进程默认 128 太大，验证 put 的淘汰逻辑用满 cap 条）
        {
            let mut s = state().lock().unwrap();
            for i in 0..cap() {
                put_locked(&mut s, format!("k{i}"), format!("v{i}"));
            }
            let oldest_seq = s.entries["k0"].seq;
            assert!(oldest_seq > 0);
        }
        // 再插一条必淘汰 k0
        put("k-new".into(), "v-new".into());
        assert!(lookup("k0").is_none(), "最旧条目应被淘汰");
        assert!(lookup("k-new").is_some());
    }

    #[test]
    fn prefetch_picks_highest_coverage_pack() {
        let _g = TEST_LOCK.lock().unwrap();
        reset_for_test();
        let sid = format!("test-warm-{}", std::process::id());
        let dir = crate::mcp::spill::spill_dir(&sid);
        let _ = std::fs::create_dir_all(&dir);
        let pack_a = dir.join("turn-a.json");
        let pack_b = dir.join("turn-b.json");
        std::fs::write(
            &pack_a,
            r#"{"items":[{"role":"user","content":"修 useChatScroll 切会话空白 heightFloor 回放窗口"}]}"#,
        )
        .unwrap();
        std::fs::write(
            &pack_b,
            r#"{"items":[{"role":"user","content":"今天天气不错出去散步"}]}"#,
        )
        .unwrap();
        let hints = vec!["heightFloor 回放窗口 空白 切会话".to_string()];
        if enabled() {
            let n = prefetch(&sid, &hints, top_n());
            assert!(n >= 1, "至少预热一条");
            assert!(lookup(&pack_a.display().to_string()).is_some(), "高覆盖包应被预热");
        }
        let _ = std::fs::remove_file(&pack_a);
        let _ = std::fs::remove_file(&pack_b);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
