//! search_history —— 检索本会话旧回合原文包（`spill/<session>/turn-<anchor>.json`）。
//! 摘要卡只带原文包指针；本工具按 2-gram / ASCII 词本地打分，返回命中包路径 + 摘录，模型再 `read` 全文。
//! 纯本地确定性、只读。
//!
//! 经验（只读 / 有界）：外部 JSON 先限单文件大小与文件数、坏文件跳过不 panic；返回摘录而非全文，避免一次灌爆上下文。

use serde_json::{json, Value};
use std::collections::HashSet;

use crate::mcp::registry::BuiltinTool;

const MAX_PACKS: usize = 300;
const MAX_PACK_BYTES: u64 = 1_500_000;

pub struct SearchHistoryTool;

fn bigrams(text: &str) -> HashSet<String> {
    crate::agent::memory::turn_workflow::bigrams(text)
}

fn clip(s: &str, max: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= max {
        t.to_string()
    } else {
        let mut o: String = t.chars().take(max).collect();
        o.push('…');
        o
    }
}

/// 把 InputItem/消息 JSON 展平成可读文本（content 字符串或 blocks[].text / input_text / tool_calls）。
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
            if let Some(role) = o.get("role").and_then(|x| x.as_str()) {
                out.push_str(&format!("[{role}] "));
            }
            if let Some(c) = o.get("content") {
                flatten(c, out);
            }
            if let Some(t) = o.get("text").and_then(|x| x.as_str()) {
                out.push_str(t);
                out.push('\n');
            }
            if let Some(tcs) = o.get("tool_calls").and_then(|x| x.as_array()) {
                for tc in tcs {
                    let name = tc.get("name").and_then(|x| x.as_str()).unwrap_or("tool");
                    let args = tc.get("arguments").and_then(|x| x.as_str()).unwrap_or("");
                    out.push_str(&format!("[tool {name}] {}\n", clip(args, 300)));
                }
            }
        }
        _ => {}
    }
}

fn ascii_tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'))
        .filter(|w| w.len() >= 2)
        .map(|w| w.to_lowercase())
        .collect()
}

/// 在 pack 文本里挑摘录：优先围绕命中的 ASCII 词 / 首个非空行。
fn excerpt(text: &str, q_tokens: &[String]) -> String {
    let low = text.to_lowercase();
    for t in q_tokens {
        if t.len() < 3 {
            continue;
        }
        if let Some(pos) = low.find(t) {
            // 按字符切：字节位置近似取窗口
            let max_before = 140usize;
            let mut start = pos;
            while start > 0 && !text.is_char_boundary(start) {
                start -= 1;
            }
            let mut s0 = start;
            let mut cnt = 0usize;
            for (i, ch) in text[start..].char_indices() {
                if i >= max_before || cnt >= 70 {
                    break;
                }
                let _ = ch;
                cnt += 1;
                s0 = start + i;
            }
            let s0 = if cnt >= 70 { s0 } else { start };
            let take: String = text[s0..].chars().take(280).collect();
            return clip(&take, 280);
        }
    }
    let head: String = text.chars().take(240).collect();
    clip(&head, 240)
}

fn search(session_id: &str, query: &str, k: usize) -> Value {
    if session_id.is_empty() {
        return json!({"ok": true, "found": false, "note": "缺少会话上下文", "hits": []});
    }
    let dir = crate::mcp::spill::spill_dir(session_id);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return json!({"ok": true, "found": false, "hits": [], "note": "本会话还没有原文包（旧回合原文包在回合摘要化时生成）"});
    };
    let qbg = bigrams(query);
    let qtokens = ascii_tokens(query);
    if qbg.is_empty() && qtokens.is_empty() {
        return json!({"ok": true, "found": false, "hits": []});
    }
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
    files.sort();
    files.truncate(MAX_PACKS);

    use crate::agent::memory::warmup;
    let mut scored: Vec<(f32, String, String, String)> = Vec::new();
    for (name, path) in &files {
        if std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) > MAX_PACK_BYTES {
            continue;
        }
        let key = path.display().to_string();
        // 热缓存读回：命中直接用缓存文本；未命中回源磁盘并写回缓存。
        let text = if let Some(cached) = warmup::lookup(&key) {
            cached
        } else {
            let t0 = std::time::Instant::now();
            let Ok(raw) = std::fs::read_to_string(path) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let mut t = String::new();
            if let Some(items) = v.get("items") {
                flatten(items, &mut t);
            } else {
                flatten(&v, &mut t);
            }
            warmup::record_read_ms(t0.elapsed().as_millis() as u64);
            warmup::put(key, t.clone());
            t
        };
        if text.trim().is_empty() {
            continue;
        }
        let dg = bigrams(&text);
        let ov = qbg.iter().filter(|g| dg.contains(*g)).count() as f32;
        let low = text.to_lowercase();
        let ascii_hit = qtokens.iter().filter(|t| low.contains(t.as_str())).count() as f32;
        let score = ov + ascii_hit * 3.0;
        if score <= 0.0 {
            continue;
        }
        let anchor = name
            .trim_start_matches("turn-")
            .trim_end_matches(".json")
            .to_string();
        scored.push((
            score,
            name.clone(),
            anchor,
            excerpt(&text, &qtokens),
        ));
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let hits: Vec<Value> = scored
        .into_iter()
        .take(k)
        .map(|(score, pack, anchor, ex)| {
            json!({
                "score": (score * 10.0).round() / 10.0,
                "anchor": anchor,
                "pack": dir.join(&pack).display().to_string(),
                "excerpt": ex,
            })
        })
        .collect();
    json!({
        "ok": true,
        "found": !hits.is_empty(),
        "hits": hits,
        "note": "摘录只是片段；要全文用 read 打开 pack 路径。",
    })
}

#[async_trait::async_trait]
impl BuiltinTool for SearchHistoryTool {
    fn name(&self) -> &'static str {
        "search_history"
    }

    fn description(&self) -> &'static str {
        "检索本会话旧回合的原文包（被回合摘要/阶段摘要压缩掉的历史原文）——「摘要常驻、原文按需」。\
         当你要找「以前某轮具体怎么做的 / 原话是什么 / 当时的命令或报错细节」，而摘要卡只有结论时调它。\
         输入 {query:\"要找的具体词/片段\", k?}；返回 {found, hits:[{anchor, pack, excerpt, score}]}。\
         拿到 pack 路径后可 read 它取全文。只读、本地、很便宜（不确定就查，别凭记忆猜）。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "要回查的旧回合细节关键词/片段" },
                "k": { "type": "integer", "minimum": 1, "maximum": 5, "default": 3, "description": "(可选) 返回条数 1–5" }
            },
            "required": ["query"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": true, "destructive": false, "idempotent": true})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if query.is_empty() {
            return Err("[SEARCH_HISTORY_BAD_ARGS] query 不能为空".into());
        }
        let k = args
            .get("k")
            .and_then(|v| v.as_u64())
            .unwrap_or(3)
            .clamp(1, 5) as usize;
        let session = args
            .get("__session")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let brief: String = query.chars().take(160).collect();
        let out = tokio::task::spawn_blocking(move || search(&session, &brief, k))
            .await
            .map_err(|e| format!("[SEARCH_HISTORY_JOIN] {e}"))?;
        Ok(out.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn finds_old_turn_pack_by_keyword() {
        let sid = format!("test-sh-{}", std::process::id());
        let dir = crate::mcp::spill::spill_dir(&sid);
        let _ = std::fs::create_dir_all(&dir);
        let pack = dir.join("turn-anchor123.json");
        let body = json!({
            "任务": 1,
            "items": [
                {"role": "user", "content": "修 useChatScroll 切会话空白问题"},
                {"role": "assistant", "content": "已把 heightFloor 封顶并跳过回放窗口预留"}
            ]
        });
        std::fs::write(&pack, body.to_string()).unwrap();
        let out = search(&sid, "heightFloor 回放窗口怎么修的", 3);
        assert_eq!(out["found"], true, "{out}");
        assert!(out["hits"][0]["excerpt"].as_str().unwrap().contains("heightFloor"));
        // 不相关查询 → 无命中
        let none = search(&sid, "今天天气怎么样", 3);
        assert_eq!(none["found"], false);
        let _ = std::fs::remove_file(&pack);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
