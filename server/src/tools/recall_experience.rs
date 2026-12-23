//! recall_experience —— 模型主动查询本地 DAW 经验库 + 代码符号索引。
//!
//! 与 experience_bridge（每轮自动注入固定规则+检查清单）分工：
//!   bridge 管"必守的规矩"（确定性）；本工具管"要不要翻旧账"（模型自己判断）。
//! 知识检索不常驻上下文——模型不确定、或觉得"以前踩过这个坑"时才调。
//! scope=code 时查代码符号索引（文件:行号:符号），一次定位，不用 search 几十轮。

use serde_json::{json, Value};

use crate::mcp::registry::BuiltinTool;

const EXP_HOME: &str = r"D:\606\2026-12-17-23-02-05";
const SCRIPT: &str = r"D:\606\2026-12-17-23-02-05\exp_assistant.py";
const CODE_SCRIPT: &str = r"D:\606\2026-12-17-23-02-05\exp_code_index.py";

pub struct RecallExperienceTool;

#[async_trait::async_trait]
impl BuiltinTool for RecallExperienceTool {
    fn name(&self) -> &'static str {
        "recall_experience"
    }

    fn description(&self) -> &'static str {
        "查询本地 DAW 研发经验库（44359 张卡：踩坑/根因/解法/工作流/Real 技能沉淀/ADR）\
         或代码符号索引（33034 张：EOS/Real/Clef 的函数/结构/文件:行号）。\
         这是你主动判断要用——当你对某个技术问题不确定、觉得「以前好像踩过这个坑」、\
         需要「这类活的标准做法」、或要「找某个功能在哪个文件哪一行」时自己调。\
         不要每轮都调（那是浪费）；不确定时才查。\
         输入 {query:\"你的问题\", scope?:\"code|knowledge\", kind?:\"workflow|lesson\", k?}。\
         scope=code 查代码位置（返回 文件:行号:符号）；scope=knowledge（默认）查经验短指令卡。\
         返回 {found, text}：knowledge 的 text 是短指令卡（做什么/依据/不要做/验证/适用，带 card_id），\
         要原文时按 card_id 回查。查不到就 found=false，别编。\
         典型：播放指针不动、ASIO 对接、UI 门禁红灯、怎么做调音台、\
         点不到命中判定在哪个文件（这种用 scope=code）。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "要查的技术问题，如「播放指针不动怎么修」"
                },
                "kind": {
                    "type": "string",
                    "enum": ["workflow", "lesson"],
                    "description": "(可选) 只查工作流卡或教训卡；不传=全查"
                },
                "k": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 5,
                    "default": 3,
                    "description": "(可选) 返回条数，最少 1，最多 5"
                },
                "scope": {
                    "type": "string",
                    "enum": ["code", "knowledge"],
                    "description": "(可选) code=查代码符号索引(文件:行号:符号)，knowledge=查经验卡(默认)"
                }
            },
            "required": ["query"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": true, "destructive": false, "idempotent": true})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("").trim();
        if query.is_empty() {
            return Err("[RECALL_BAD_ARGS] query 不能为空".into());
        }
        let kind = args.get("kind").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
            .map(|s| s.to_string());  // owned：spawn_blocking 需要 'static
        let scope = args.get("scope").and_then(|v| v.as_str()).unwrap_or("knowledge").to_string();
        let k = args.get("k").and_then(|v| v.as_u64()).unwrap_or(3).clamp(1, 5);
        let brief: String = query.chars().take(160).collect();

        // Engram 式本地查表快路径：knowledge = n-gram ∪ 语义向量表；code = 代码符号表（exp_code.jsonl）。
        // 命中即返回 —— 零子进程、零 Python。
        if scope == "code" {
            if let Some(local) = crate::agent::memory::engram::code_lookup(&brief, k as usize) {
                return Ok(json!({"ok": true, "found": true, "text": local, "via": "engram"}).to_string());
            }
        } else if let Some(local) =
            crate::agent::memory::engram::recall(&brief, k as usize, kind.as_deref()).await
        {
            let rubric_ids = crate::agent::eval::rubric_ids_from_text(&local);
            return Ok(json!({
                "ok": true,
                "found": true,
                "text": local,
                "via": "engram",
                "entry": "unified",
                "rubric_ids": rubric_ids,
            }).to_string());
        }

        // 本地未命中 → Python 语义兜底：先确保 bge-m3(8082) 在线（`ensure_embedding` 幂等自启）。
        // 关闭：REAL_EXP_ENGRAM=0（回旧路径）或 REAL_EXP_SEMANTIC=0（只要本地表）。
        if crate::agent::memory::engram::enabled() && !crate::agent::memory::engram::semantic_enabled() {
            return Ok(json!({"ok": true, "found": false, "text": ""}).to_string());
        }
        let _ = crate::agent::memory::engram::ensure_embedding().await;

        // Python 语义兜底实测 ~13s（多路索引加载）：超时给足 30s（仅模型主动查、本地未命中时才走）
        let out = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            tokio::task::spawn_blocking(move || {
                let mut cmd = std::process::Command::new("python");
                if scope == "code" {
                    // 代码符号索引：一次落到 文件:行号:符号
                    cmd.arg(CODE_SCRIPT).arg("query").arg(&brief).arg("-k").arg(k.to_string());
                } else {
                    cmd.arg(SCRIPT).arg("recall").arg(&brief).arg("-k").arg(k.to_string());
                    if let Some(kk) = kind {
                        cmd.arg("--kind").arg(kk);
                    }
                }
                cmd.current_dir(EXP_HOME).output()
            })
            .await
        })
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|r| r.ok());

        let text = out
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let found = !text.is_empty() && !text.contains("未召回") && !text.contains("(未命中)");
        Ok(json!({"ok": true, "found": found, "text": text}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_declares_query_required() {
        let s = RecallExperienceTool.input_schema();
        assert_eq!(s["required"][0], "query");
        assert_eq!(RecallExperienceTool.name(), "recall_experience");
    }

    #[test]
    fn annotations_are_read_only() {
        let a = RecallExperienceTool.annotations();
        assert_eq!(a["read_only"], true);
        assert_eq!(a["destructive"], false);
    }
}
