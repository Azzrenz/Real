//! 经验库工具面：写一条经验 / 列 / 删。命中与注入由后端每轮自动做（旁白）。

use serde_json::{json, Value};

use crate::agent::experience;
use crate::mcp::registry::BuiltinTool;

pub struct ExperienceTool;

#[async_trait::async_trait]
impl BuiltinTool for ExperienceTool {
    fn name(&self) -> &'static str { "experience" }

    fn description(&self) -> &'static str {
        "管理**经验库**（硬规则命中的做法/规矩：比如「立项用 D:/REA 文件夹」）。\
         平时它不进上下文；**只有用户原话命中 triggers 里的词/路径前缀时**，后端自动以〔经验命中〕旁白告诉模型。\
         操作：`list` 列出全部；`add` 传 `{text, triggers:[关键词或路径前缀], source}` 加一条；`remove` 传 `id`。\
         什么时候 add：用户说了一次「以后都/下次用…」的做法，或踩坑得出了下次要避开的规则——一条一句话，\
         triggers 写会出现在请求里的词（别写太泛，免得误命中）。\
         查外部大经验库请用 `recall_experience` 工具（本工具只管本地经验树）。\
         返回：JSON `{ok:true, items:[…]}` / `{ok:true, added:{…}}` / `{ok:true, removed:bool}` 或 [EXPERIENCE_*] 错误码。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["list", "add", "remove", "propose", "candidates", "accept", "reject"]},
                "text": {"type": "string"},
                "triggers": {"type": "array", "items": {"type": "string"}},
                "source": {"type": "string"},
                "parent": {"type": "string", "description": "(可选)父经验 id：命中按根→子递进，先中父才看子"},
                "auto": {"type": "boolean", "description": "true=AI 已确认这条可复用，直接入树；false/缺省=留候选等人确认"},
                "id": {"type": "string"}
            },
            "required": ["action"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": false, "destructive": false, "idempotent": false})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let Some(pool) = crate::db::global_pool() else {
            return Err("[EXPERIENCE_NO_DB] 数据库尚未就绪，稍后再试。".into());
        };
        let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
        match action {
            "list" => Ok(json!({"ok": true, "items": experience::list(pool).await}).to_string()),
            "add" => {
                let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let triggers: Vec<String> = args
                    .get("triggers").and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str()).map(|x| x.to_string()).collect())
                    .unwrap_or_default();
                if text.is_empty() || triggers.is_empty() {
                    return Err("[EXPERIENCE_BAD_ARGS] add 需要非空的 text 与 triggers".into());
                }
                let src = args.get("source").and_then(|v| v.as_str()).unwrap_or("");
                let parent = args.get("parent").and_then(|v| v.as_str()).map(|x| x.trim()).filter(|x| !x.is_empty());
                let added = experience::add(pool, &text, triggers, src, parent)
                    .await
                    .map_err(|e| format!("[EXPERIENCE_IO] {e}"))?;
                Ok(json!({"ok": true, "added": added}).to_string())
            }
            "propose" => {
                let text = args.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let triggers: Vec<String> = args.get("triggers").and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str()).map(|x| x.to_string()).collect()).unwrap_or_default();
                let src = args.get("source").and_then(|v| v.as_str()).unwrap_or("");
                let parent = args.get("parent").and_then(|v| v.as_str()).map(|x| x.trim()).filter(|x| !x.is_empty());
                let auto = args.get("auto").and_then(|v| v.as_bool()).unwrap_or(false);
                let c = experience::propose(pool, &text, triggers, src, parent, auto).await
                    .map_err(|e| format!("[EXPERIENCE_IO] {e}"))?;
                Ok(json!({"ok": true, "candidate": c, "auto_added": auto}).to_string())
            }
            "candidates" => Ok(json!({"ok": true, "items": experience::candidates(pool).await}).to_string()),
            "accept" => {
                let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
                Ok(json!({"ok": true, "accepted": experience::accept(pool, id).await.map_err(|e| format!("[EXPERIENCE_IO] {e}"))?}).to_string())
            }
            "reject" => {
                let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
                Ok(json!({"ok": true, "removed": experience::reject(pool, id).await.map_err(|e| format!("[EXPERIENCE_IO] {e}"))?}).to_string())
            }
            "remove" => {
                let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let removed = experience::remove(pool, id).await.map_err(|e| format!("[EXPERIENCE_IO] {e}"))?;
                Ok(json!({"ok": true, "removed": removed}).to_string())
            }
            other => Err(format!("[EXPERIENCE_BAD_ACTION] 不支持的 action: {other}")),
        }
    }
}
