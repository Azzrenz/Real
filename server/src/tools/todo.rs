//! 本次任务待办的工具面：模型用它写 / 更新「本次待办」，用户也能在结果区勾选。

use serde_json::{json, Value};

use crate::agent::todo::{self, TodoItem};
use crate::mcp::registry::BuiltinTool;

pub struct TodoTool;

#[async_trait::async_trait]
impl BuiltinTool for TodoTool {
    fn name(&self) -> &'static str {
        "todo"
    }

    fn description(&self) -> &'static str {
        "写/更新**本次任务的待办清单**（多步任务开干前写一版，每完成一步就更新状态）。\
         items 是**整张表的替换**：每项 `{text, status}`，status 只有 todo / doing / done。\
         传空数组 = 清空。小活（三句话能说完）不要建清单。\
         这是监督用的：每轮你都会在上下文里看到它，没勾完前不要宣称「全部做完」。\
         返回：JSON（ok / summary / items）或 [TODO_*] 开头的错误码。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "text": {"type": "string"},
                            "status": {"type": "string", "enum": ["todo", "doing", "done"]}
                        },
                        "required": ["text"]
                    }
                }
            },
            "required": ["items"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": false, "destructive": false, "idempotent": false})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let sid = crate::agent::memory::exocortex::resolve_session(&args);
        if sid.is_empty() {
            return Err("[TODO_NO_SESSION] 拿不到会话 id：本工具只在会话内可用。".into());
        }
        let Some(pool) = crate::db::global_pool() else {
            return Err("[TODO_NO_DB] 数据库尚未就绪，稍后再试。".into());
        };
        let items: Vec<TodoItem> = args
            .get("items")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|x| TodoItem {
                        text: x.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string(),
                        status: x.get("status").and_then(|t| t.as_str()).unwrap_or("todo").to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        todo::set(pool, &sid, items).await.map_err(|e| format!("[TODO_IO] {e}"))?;
        let now = todo::list(pool, &sid).await;
        Ok(json!({
            "ok": true,
            "summary": todo::summary_line(&now),
            "items": now,
        })
        .to_string())
    }
}
