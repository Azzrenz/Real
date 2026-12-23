//! 工具记忆：把反复使用的辅助脚本 / 命令 / 工具用法沉淀为固定工具与用法提示。
//! 每轮收尾扫 tool_calls 按签名累计 uses/sessions（run 脚本→代码 hash；run 命令→前三 token 骨架；其他工具→工具名）；
//! 离线整理晋升：脚本写入 `scripts/auto-*.py`（带 docstring，进常用脚本库索引），命令/工具记为固定模式；
//! 装配 memory_ctx 时 `hint_for_sigs` 按当轮原话命中提示「先复用」；归因权重按成功/失败调整。
//!
//! 经验（文件安全）：自动写脚本只新建不覆盖（已存在直接返回）；过滤 ls/cd/grep 等导航命令，避免噪声入库。
//! 经验（阈值 / 淘汰）：沉淀用「跨会话数或使用次数」双阈值，并结合结果归因撤下反复失败的工具；不能一次偶发就永久化。

use crate::agent::memory::turn_workflow::{bigrams, fnv1a_hex};
use crate::db::repos::MessageRow;
use crate::error::AppResult;
use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;

/// 晋升门槛：出现在 ≥N 个不同会话，或累计使用 ≥M 次
pub const PROMOTE_MIN_SESSIONS: i64 = 2;
pub const PROMOTE_MIN_USES: i64 = 5;
/// 脚本最大字符数（太长的临时脚本不当固定工具）
const SCRIPT_MAX_CHARS: usize = 8000;
/// 每轮最多晋升候选
const PROMOTE_SCAN: i64 = 20;

pub fn enabled() -> bool {
    !matches!(
        std::env::var("REAL_TOOL_MEMORY").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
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

#[derive(Debug, Clone)]
pub struct ToolUse {
    pub tool: String,
    pub sig: String,
    pub label: String,
    pub body_json: String,
}

fn run_use(a: Option<&Value>) -> Option<ToolUse> {
    let a = a?;
    if let Some(sc) = a.get("script") {
        let lang = sc.get("lang").and_then(|x| x.as_str()).unwrap_or("py").to_string();
        let code = sc.get("code").and_then(|x| x.as_str()).unwrap_or("");
        let t = code.trim();
        if t.chars().count() < 20 || t.chars().count() > SCRIPT_MAX_CHARS {
            return None;
        }
        let first = t
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
            .unwrap_or("");
        let label = clip(first, 64);
        let sig = format!("script:{}:{}", lang, &fnv1a_hex(code.as_bytes())[..12]);
        let body = serde_json::json!({ "lang": lang, "code": code });
        return Some(ToolUse {
            tool: "run".into(),
            sig,
            label,
            body_json: body.to_string(),
        });
    }
    let cmd = a.get("command").and_then(|x| x.as_str()).unwrap_or("").trim();
    if cmd.is_empty() {
        return None;
    }
    let toks: Vec<&str> = cmd.split_whitespace().collect();
    let first = toks.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    // 纯导航/查看类命令不记（噪声）
    if matches!(
        first.as_str(),
        "cd" | "ls" | "pwd" | "echo" | "clear" | "dir" | "type" | "cat" | "head" | "tail"
            | "grep" | "find" | "where" | "which" | "tasklist" | "netstat"
    ) {
        return None;
    }
    let skeleton: String = toks
        .iter()
        .take(3)
        .map(|s| s.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    if skeleton.chars().count() < 4 {
        return None;
    }
    let sig = format!("cmd:{}", &fnv1a_hex(skeleton.as_bytes())[..12]);
    let body = serde_json::json!({ "command": clip(cmd, 400), "skeleton": skeleton });
    Some(ToolUse {
        tool: "run".into(),
        sig,
        label: clip(cmd, 72),
        body_json: body.to_string(),
    })
}

/// 从消息里抽本轮用到的工具签名（run 脚本 / run 命令骨架 / 其他工具名）。
pub fn extract_usage(rows: &[MessageRow]) -> Vec<ToolUse> {
    let mut out = Vec::new();
    for m in rows {
        if m.role != "assistant" {
            continue;
        }
        let Some(ij) = m.item_json.as_deref() else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(ij) else {
            continue;
        };
        let Some(tcs) = v.get("tool_calls").and_then(|x| x.as_array()) else {
            continue;
        };
        for tc in tcs {
            let name = tc.get("name").and_then(|x| x.as_str()).unwrap_or("tool").to_string();
            let args = tc.get("arguments").and_then(|x| x.as_str()).unwrap_or("");
            let av: Option<Value> = serde_json::from_str(args).ok();
            let u = if name == "run" {
                run_use(av.as_ref())
            } else {
                Some(ToolUse {
                    tool: name.clone(),
                    sig: format!("tool:{name}"),
                    label: name.clone(),
                    body_json: serde_json::json!({ "sample": clip(args, 160) }).to_string(),
                })
            };
            if let Some(u) = u {
                out.push(u);
            }
        }
    }
    out
}

/// 累计一轮的工具使用（uses +1；新会话首次出现 → sessions +1）。
pub async fn record_turn(pool: &SqlitePool, session_id: &str, rows: &[MessageRow]) -> AppResult<usize> {
    let uses = extract_usage(rows);
    let mut n = 0usize;
    for u in uses {
        sqlx::query(
            "INSERT INTO tool_usage (tool, sig, label, body_json, uses, sessions, promoted, created_at, last_used_at)
             VALUES (?1, ?2, ?3, ?4, 1, 0, 0, datetime('now'), datetime('now'))
             ON CONFLICT(tool, sig) DO UPDATE SET
                 uses = uses + 1,
                 last_used_at = datetime('now'),
                 label = CASE WHEN tool_usage.label = '' THEN excluded.label ELSE tool_usage.label END",
        )
        .bind(&u.tool)
        .bind(&u.sig)
        .bind(&u.label)
        .bind(&u.body_json)
        .execute(pool)
        .await?;
        let ins = sqlx::query(
            "INSERT OR IGNORE INTO tool_usage_sessions (tool, sig, session_id) VALUES (?1, ?2, ?3)",
        )
        .bind(&u.tool)
        .bind(&u.sig)
        .bind(session_id)
        .execute(pool)
        .await?;
        if ins.rows_affected() > 0 {
            sqlx::query("UPDATE tool_usage SET sessions = sessions + 1 WHERE tool = ?1 AND sig = ?2")
                .bind(&u.tool)
                .bind(&u.sig)
                .execute(pool)
                .await?;
        }
        n += 1;
    }
    Ok(n)
}

/// 回合结束（后台 spawn）：把本轮工具使用记进工具记忆。
pub async fn on_turn_end(state: &crate::state::AppState, session_id: &str) {
    if !enabled() {
        return;
    }
    let Ok(rows) = crate::db::repos::list_messages(&state.pool, session_id).await else {
        return;
    };
    let Some(pos) = rows
        .iter()
        .rposition(|m| m.role == "user" && !is_interjection_row(m))
    else {
        return;
    };
    match record_turn(&state.pool, session_id, &rows[pos..]).await {
        Ok(n) if n > 0 => tracing::debug!(session = %session_id, n, "工具记忆：本轮使用已累计"),
        _ => {}
    }
}

fn is_interjection_row(m: &MessageRow) -> bool {
    m.item_json
        .as_deref()
        .map(|j| j.contains("\"interjection\":true") || j.contains("\"interjection\": true"))
        .unwrap_or(false)
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct ToolPromoteReport {
    pub promoted_scripts: usize,
    pub promoted_patterns: usize,
}

/// 脚本文件名：auto-<ascii 片段>-<hash 尾 6>.<ext>（无 ascii 片段用 tool）
fn script_stem(label: &str, sig: &str) -> String {
    let ascii: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    let base: String = if ascii.len() >= 4 {
        ascii.chars().take(18).collect()
    } else {
        "tool".to_string()
    };
    let tail: String = sig.chars().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect();
    format!("auto-{base}-{tail}")
}

fn ext_for(lang: &str) -> (&'static str, &'static str) {
    match lang.to_ascii_lowercase().as_str() {
        "py" | "python" | "python3" => ("py", "#"),
        "js" | "javascript" | "mjs" => ("js", "//"),
        "ts" | "typescript" => ("ts", "//"),
        "sh" | "bash" | "shell" => ("sh", "#"),
        "ps1" | "powershell" => ("ps1", "#"),
        _ => ("txt", "#"),
    }
}

/// 把脚本正文写成常用脚本库文件（不覆盖已有文件）；返回落盘路径。
fn write_script(label: &str, lang: &str, code: &str, sig: &str, uses: i64, sessions: i64) -> Option<String> {
    let dir = crate::path::data_root::scripts_dir();
    let (ext, cmt) = ext_for(lang);
    let stem = script_stem(label, sig);
    let path = dir.join(format!("{stem}.{ext}"));
    if path.exists() {
        return Some(path.to_string_lossy().to_string());
    }
    let summary = format!("{} · 自动沉淀的固定工具（复用 {} 次 / {} 会话）", clip(label, 40), uses, sessions);
    let body = if ext == "py" {
        let t = code.trim_start();
        if t.starts_with("\"\"\"") || t.starts_with("'''") || t.starts_with("#!") {
            // 已有 docstring/shebang：仅在 shebang 后补一行说明避免破坏解释器行
            if t.starts_with("#!") {
                let mut lines = t.lines();
                let shebang = lines.next().unwrap_or("");
                format!("{shebang}\n# {summary}\n{}\n", lines.collect::<Vec<_>>().join("\n"))
            } else {
                format!("{code}\n")
            }
        } else {
            format!("\"\"\"{summary}\"\"\"\n{code}\n")
        }
    } else {
        format!("{cmt} {summary}\n{code}\n")
    };
    std::fs::write(&path, body).ok()?;
    Some(path.to_string_lossy().to_string())
}

/// 晋升（consolidate::run_once 每日调）：达到门槛的候选 → 落盘脚本 / 记为固定模式。
pub async fn promote_due(pool: &SqlitePool) -> AppResult<ToolPromoteReport> {
    let mut rep = ToolPromoteReport::default();
    if !enabled() {
        return Ok(rep);
    }
    let rows: Vec<(String, String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT tool, sig, label, body_json, uses, sessions FROM tool_usage
          WHERE promoted = 0 AND (sessions >= ?1 OR uses >= ?2)
          ORDER BY uses DESC LIMIT ?3",
    )
    .bind(PROMOTE_MIN_SESSIONS)
    .bind(PROMOTE_MIN_USES)
    .bind(PROMOTE_SCAN)
    .fetch_all(pool)
    .await?;

    for (tool, sig, label, body_json, uses, sessions) in rows {
        let body: Value = serde_json::from_str(&body_json).unwrap_or(Value::Null);
        let kind = sig.split(':').next().unwrap_or("");
        let mut artifact = String::new();
        let mut note = format!("自动工具化：{uses} 次使用 / {sessions} 个会话");
        if kind == "script" {
            let lang = body.get("lang").and_then(|x| x.as_str()).unwrap_or("py");
            let code = body.get("code").and_then(|x| x.as_str()).unwrap_or("");
            if let Some(p) = write_script(&label, lang, code, &sig, uses, sessions) {
                artifact = p;
                rep.promoted_scripts += 1;
            } else {
                continue;
            }
        } else {
            if kind == "cmd" {
                if let Some(sk) = body.get("skeleton").and_then(|x| x.as_str()) {
                    note = format!("{note}；固定命令模式：{sk}");
                }
            }
            rep.promoted_patterns += 1;
        }
        if let Err(e) = sqlx::query(
            "UPDATE tool_usage SET promoted = 1, artifact = ?3, note = ?4
              WHERE tool = ?1 AND sig = ?2",
        )
        .bind(&tool)
        .bind(&sig)
        .bind(&artifact)
        .bind(&note)
        .execute(pool)
        .await
        {
            tracing::warn!(error = %e, sig = %sig, "工具记忆：晋升落库失败");
        }
    }
    if rep.promoted_scripts > 0 || rep.promoted_patterns > 0 {
        tracing::info!(
            scripts = rep.promoted_scripts,
            patterns = rep.promoted_patterns,
            "工具记忆：本轮晋升固定工具"
        );
    }
    Ok(rep)
}

/// 装配 memory_ctx 时的工具记忆提示：当轮原话命中已晋升条目才给（最多 2 条，≤500 字）。
/// 返回 (文本, 命中的 sig 列表) —— 后者供结果归因回写 used_ok / used_fail。
pub async fn hint_for_sigs(pool: &SqlitePool, input: &str) -> Option<(String, Vec<String>)> {
    if !enabled() || input.trim().is_empty() {
        return None;
    }
    let rows: Vec<(String, String, String, String, i64, String, i64, i64)> = sqlx::query_as(
        "SELECT sig, label, body_json, note, uses, artifact, used_ok, used_fail FROM tool_usage
          WHERE promoted = 1 ORDER BY uses DESC LIMIT 40",
    )
    .fetch_all(pool)
    .await
    .ok()?;
    if rows.is_empty() {
        return None;
    }
    let qg = bigrams(input);
    let ql = input.to_lowercase();
    let mut scored: Vec<(f32, usize)> = Vec::new();
    for (i, (sig, label, body_json, note, _, _, _, _)) in rows.iter().enumerate() {
        let body: Value = serde_json::from_str(body_json).unwrap_or(Value::Null);
        let mut text = format!("{label} {note}");
        if let Some(sk) = body.get("skeleton").and_then(|x| x.as_str()) {
            text.push(' ');
            text.push_str(sk);
        }
        let ascii_hit = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'))
            .filter(|w| w.len() >= 3)
            .any(|w| ql.contains(&w.to_lowercase()));
        let tg = bigrams(&text);
        let ov = qg.iter().filter(|g| tg.contains(*g)).count();
        let mut score = if ov >= 2 { ov as f32 * 0.5 } else { 0.0 };
        if ascii_hit {
            score += 1.0;
        }
        if sig.starts_with("script:") {
            score += 0.1;
        }
        // 结果归因权重：成功加权、失败降权
        let (ok, fail) = (&rows[i].6, &rows[i].7);
        let w = (1.0 + 0.15 * ((*ok).max(0) as f32).min(4.0) - 0.25 * ((*fail).max(0) as f32).min(4.0)).clamp(0.3, 1.5);
        score *= w;
        if score > 0.0 {
            scored.push((score, i));
        }
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut lines: Vec<String> = Vec::new();
    let mut sigs: Vec<String> = Vec::new();
    for (_, i) in scored.into_iter().take(2) {
        let (sig, label, body_json, _note, uses, artifact, _, _) = &rows[i];
        let body: Value = serde_json::from_str(body_json).unwrap_or(Value::Null);
        if sig.starts_with("script:") && !artifact.is_empty() {
            lines.push(format!(
                "▸ 现成脚本：{}（用过 {uses} 次）→ {} —— 先 read/直接跑，别再重写",
                clip(label, 40),
                artifact
            ));
        } else if sig.starts_with("cmd:") {
            let sample = body.get("command").and_then(|x| x.as_str()).unwrap_or("");
            lines.push(format!(
                "▸ 命令模式：{}（用过 {uses} 次；样例：{}）",
                clip(label, 50),
                clip(sample, 90)
            ));
        } else {
            lines.push(format!("▸ 工具用法：{}（用过 {uses} 次）", clip(label, 40)));
        }
        sigs.push(sig.clone());
    }
    if lines.is_empty() {
        return None;
    }
    Some((
        format!(
            "【工具记忆 · 以往常用（先复用现成的，不要再从零写）】\n{}",
            lines.join("\n")
        ),
        sigs,
    ))
}

/// 结果归因：工具/脚本被注入后本轮成功（used_ok+1）或失败（used_fail+1）。
/// 失败 ≥3 且 ≥2×成功+2 → 撤下固定工具（promoted=0，停止注入；统计保留）。
pub async fn record_outcome(pool: &SqlitePool, sig: &str, ok: bool) -> AppResult<()> {
    let sql = if ok {
        "UPDATE tool_usage SET used_ok = used_ok + 1 WHERE sig = ?1"
    } else {
        "UPDATE tool_usage SET used_fail = used_fail + 1 WHERE sig = ?1"
    };
    sqlx::query(sql).bind(sig).execute(pool).await?;
    if !ok {
        let row: Option<(i64, i64)> =
            sqlx::query_as("SELECT used_ok, used_fail FROM tool_usage WHERE sig = ?1 LIMIT 1")
                .bind(sig)
                .fetch_optional(pool)
                .await?;
        if let Some((o, f)) = row {
            if f >= 3 && f >= o * 2 + 2 {
                sqlx::query(
                    "UPDATE tool_usage SET promoted = 0, note = ?2 WHERE sig = ?1",
                )
                .bind(sig)
                .bind(format!("结果归因：命中后失败 {f} 次（成功 {o} 次）→ 撤下固定工具"))
                .execute(pool)
                .await?;
                tracing::warn!(sig, ok = o, fail = f, "工具记忆：反复失败，已撤下固定工具");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(tool: &str, args: Value) -> MessageRow {
        MessageRow {
            id: "m".into(),
            session_id: "s".into(),
            role: "assistant".into(),
            content: String::new(),
            item_json: Some(
                json!({"tool_calls": [{"name": tool, "arguments": args.to_string()}]}).to_string(),
            ),
            created_at: String::new(),
        }
    }

    async fn test_pool() -> SqlitePool {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    #[test]
    fn extracts_script_command_and_tool_signatures() {
        let rows = vec![
            msg("run", json!({"script": {"lang": "py", "code": "import json\nprint(json.dumps({'a': 1}))\n"}})),
            msg("run", json!({"command": "cargo test --lib foo"})),
            msg("run", json!({"command": "ls -la"})),
            msg("verify", json!({"mode": "all"})),
        ];
        let u = extract_usage(&rows);
        assert_eq!(u.len(), 3, "ls 被过滤：{u:?}");
        assert!(u[0].sig.starts_with("script:py:"));
        assert!(u[1].sig.starts_with("cmd:"));
        assert_eq!(u[2].sig, "tool:verify");
    }

    #[tokio::test]
    async fn frequent_script_is_promoted_and_hinted() {
        let pool = test_pool().await;
        let code = "import json, sys\nprint(json.dumps({'ok': True}))\n";
        let rows = vec![msg("run", json!({"script": {"lang": "py", "code": code}}))];
        // 跨两个会话各用一次 → 达到晋升门槛
        record_turn(&pool, "s1", &rows).await.unwrap();
        record_turn(&pool, "s2", &rows).await.unwrap();
        let rep = promote_due(&pool).await.unwrap();
        assert_eq!(rep.promoted_scripts, 1, "脚本应被晋升为固定工具");
        let (promoted, artifact): (i64, String) =
            sqlx::query_as("SELECT promoted, artifact FROM tool_usage LIMIT 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(promoted, 1);
        assert!(artifact.ends_with(".py"), "落盘为脚本库 .py：{artifact}");
        assert!(std::path::Path::new(&artifact).exists(), "脚本文件应已写出：{artifact}");
        let txt = std::fs::read_to_string(&artifact).unwrap();
        assert!(txt.contains("自动沉淀的固定工具"), "带 docstring 说明");
        // 第二次晋升幂等
        let rep2 = promote_due(&pool).await.unwrap();
        assert_eq!(rep2.promoted_scripts, 0);
        // 命中提示
        let hint = hint_for_sigs(&pool, "帮我跑一下 json dumps 的脚本").await;
        assert!(hint.is_some());
        let _ = std::fs::remove_file(&artifact);
    }
}
