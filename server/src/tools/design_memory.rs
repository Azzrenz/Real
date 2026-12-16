//! 设计记忆「外核」的工具面（MCP 风格：存 / 取 / 提炼 / 作废，四个原子工具）。
//!
//! 为什么不塞进 prompt：100 轮 UI 项目产生的经验若每轮全文回灌，很快就把上下文淹了；
//! 挂成工具后，模型只在"要改 UI / 用户给了反馈 / 阶段收尾"时按需取，且能写回。

use serde_json::{json, Value};

use crate::agent::memory::exocortex as exo;
use crate::mcp::registry::BuiltinTool;

fn context(args: &Value) -> Result<(&'static sqlx::SqlitePool, String, String), String> {
    let pool = crate::db::global_pool().ok_or_else(|| {
        "[DESIGN_MEMORY_NO_DB] 设计记忆外核尚未就绪（后端未注入数据库连接），本次请用文件记录，不要重试本工具".to_string()
    })?;
    let ws = exo::resolve_workspace(args);
    if ws.is_empty() {
        return Err(
            "[DESIGN_MEMORY_NO_WORKSPACE] 本会话还没有**可用**工程根（库里的值不存在或指向附件暂存目录，已忽略）。\
             这条与文件修改无关，不要因此改用 run+python 脚本。\
             解法：从本轮正在修改的文件路径取工程根（往上找含 Cargo.toml / package.json / .git 的那一层，\
             例如 D:/Clef），显式传 workspace 参数重试本工具；或让用户说一句「根是 D:\\Clef」。"
                .to_string(),
        );
    }
    Ok((pool, ws, exo::resolve_session(args)))
}

fn s(args: &Value, key: &str) -> String {
    args.get(key).and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
}

// ────────────────────────────── write ──────────────────────────────

pub struct DesignMemoryWriteTool;

#[async_trait::async_trait]
impl BuiltinTool for DesignMemoryWriteTool {
    fn name(&self) -> &'static str {
        "design_memory_write"
    }

    fn description(&self) -> &'static str {
        "把一条**项目设计判决**写进外核（跨会话生效；每次写入自动重建项目根目录的 design-memory.md）。\
         什么时候用：① 用户明确否掉/定稿了某个界面做法 ② 你为一个视觉决策给出了被接受的理由 \
         ③ 阶段收尾从 design_memory_distill 的素材里确认了规则。\
         不是什么：不是聊天记录，不是「我觉得这样更好看」，不是把整段方案塞进来。\
         字段：rule 一句话可执行（含数值/状态/条件，不超过两行）；because 为什么；\
         applies_when 什么情况下适用；evidence 证据（用户原话片段 / 文件:行 / 第几轮）；\
         counter_example 反例（可选但强烈建议）；key 可选，同 key 再写＝覆盖并留历史。\
         含「我觉得/感觉/可能/更好看/高级感」这类主观词的会被拒绝——请改写成可检查的事实。\
         写之前先 design_memory_search 看有没有同主题旧卡，重复就别再写一条。\
         返回 JSON：saved / key / rule / workspace / mirror（人可读镜像路径）/ updated_at。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "rule": {"type": "string", "description": "判决本身，一句话，可执行、可检查，不超过两行"},
                "because": {"type": "string", "description": "为什么这么定：设计目标、用户原话、数据或失败教训"},
                "applies_when": {"type": "string", "description": "适用条件与边界：哪些页面/组件/场景该用，哪些不该"},
                "counter_example": {"type": "string", "description": "反例：什么时候这么做会是错的（可选）"},
                "evidence": {"type": "string", "description": "证据：用户原话片段、文件:行、或「第N轮」；没有证据不许写"},
                "key": {"type": "string", "description": "稳定键（可选，英文小写+连字符）；同 key 覆盖旧判决并保留历史"},
                "workspace": {"type": "string", "description": "项目根（可选）；不传就用后端注入的当前会话工程根"}
            },
            "required": ["rule", "because", "applies_when", "evidence"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": false, "destructive": false, "idempotent": true})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let (pool, ws, sid) = context(&args)?;
        let rule = s(&args, "rule");
        let because = s(&args, "because");
        let applies_when = s(&args, "applies_when");
        let evidence = s(&args, "evidence");
        let counter = s(&args, "counter_example");
        let key = {
            let k = s(&args, "key")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect::<String>()
                .to_lowercase();
            if k.is_empty() { exo::derive_key(&rule) } else { k }
        };
        let card = exo::upsert(
            pool, &ws, &sid, &key, &rule, &because, &applies_when, &counter, &evidence,
        )
        .await?;
        Ok(json!({
            "saved": true,
            "key": card.key,
            "rule": card.rule,
            "workspace": ws,
            "mirror": format!("{}/{}", ws.trim_end_matches(['\\','/']), exo::MIRROR_FILE),
            "updated_at": card.updated_at,
            "note": "已写入外核并在下一轮自动注入；若这条判决当时就违反了某条 rubric，请一并说明"
        })
        .to_string())
    }
}

// ────────────────────────────── search ─────────────────────────────

pub struct DesignMemorySearchTool;

#[async_trait::async_trait]
impl BuiltinTool for DesignMemorySearchTool {
    fn name(&self) -> &'static str {
        "design_memory_search"
    }

    fn description(&self) -> &'static str {
        "检索本项目的设计判决。**动 UI 之前先查一次**——已经定过的间距/字阶/配色/组件状态，不许重新发明，\
         也不许凭「这次感觉不一样」违反。query 留空＝按命中频次列出全部活跃判决。\
         返回每条的 key / rule / because / applies_when / counter_example / evidence / status。\
         要覆盖某条就用同 key 调 design_memory_write；要作废就 design_memory_supersede。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": "关键词（可留空＝列全部）；支持空格分隔多词，命中判决/适用条件权重更高"},
                "limit": {"type": "integer", "description": "最多返回几条，默认 12，上限 50"},
                "workspace": {"type": "string", "description": "项目根（可选）；不传就用当前会话工程根"}
            }
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": true, "destructive": false, "idempotent": true})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let (pool, ws, _) = context(&args)?;
        let query = s(&args, "query");
        let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(12) as usize;
        let cards = exo::search(pool, &ws, &query, limit).await?;
        let items: Vec<Value> = cards
            .iter()
            .map(|c| {
                json!({
                    "key": c.key, "rule": c.rule, "because": c.because,
                    "applies_when": c.applies_when, "counter_example": c.counter_example,
                    "evidence": c.evidence, "status": c.status, "hits": c.hits,
                    "updated_at": c.updated_at
                })
            })
            .collect();
        Ok(json!({
            "workspace": ws, "query": query, "count": items.len(), "cards": items,
            "empty_hint": if items.is_empty() {
                "本项目还没有相关判决。做完第一版界面、用户给了明确反馈后，用 design_memory_distill 提炼。"
            } else { "" }
        })
        .to_string())
    }
}

// ────────────────────────────── distill ────────────────────────────

pub struct DesignMemoryDistillTool;

#[async_trait::async_trait]
impl BuiltinTool for DesignMemoryDistillTool {
    fn name(&self) -> &'static str {
        "design_memory_distill"
    }

    fn description(&self) -> &'static str {
        "从本会话最近的 N 轮里**提炼设计判决的素材**（不直接写入外核）。\
         触发时机：一个界面定稿时、用户明确否决某方案时、每约 20 轮。\
         返回 signals（reject / accept / topic 三类，带轮次与原话片段）＋ existing_cards（已有判决，防重复）。\
         你要做的是：把其中真正构成判决的用 design_memory_write 写卡，最多 9 条；\
         topic 只是话题不要写成规则；写不出理由/适用条件/证据的直接丢掉。\
         宁可少写，也不要往记忆里灌噪声——记忆膨胀比没记忆更糟。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "turns": {"type": "integer", "description": "回看多少轮消息，默认 20，上限 200"},
                "workspace": {"type": "string", "description": "项目根（可选）；不传就用当前会话工程根"}
            }
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": true, "destructive": false, "idempotent": true})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let (pool, ws, sid) = context(&args)?;
        let turns = args.get("turns").and_then(|v| v.as_u64()).unwrap_or(20) as usize;
        exo::distill(pool, &ws, &sid, turns).await.map(|v| v.to_string())
    }
}

// ────────────────────────────── supersede ──────────────────────────

pub struct DesignMemorySupersedeTool;

#[async_trait::async_trait]
impl BuiltinTool for DesignMemorySupersedeTool {
    fn name(&self) -> &'static str {
        "design_memory_supersede"
    }

    fn description(&self) -> &'static str {
        "把一条判决标记为作废（**不删除**：留着可追溯，只是不再注入）。\
         用于：用户改口、规则被新证据推翻、或长期没被引用已过时。\
         必须给 reason（谁/什么否掉了它）。若只是要修正措辞或数值，改用同 key 的 design_memory_write 覆盖。\
         返回 JSON：superseded（是否真的作废）/ key / reason / hint。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "key": {"type": "string", "description": "要作废的判决键（先 design_memory_search 拿到）"},
                "reason": {"type": "string", "description": "作废理由：谁在什么情况下否掉了它 / 哪条新证据推翻了它"},
                "workspace": {"type": "string", "description": "项目根（可选）；不传就用当前会话工程根"}
            },
            "required": ["key", "reason"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": false, "destructive": true, "idempotent": true})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let (pool, ws, _) = context(&args)?;
        let key = s(&args, "key");
        let reason = s(&args, "reason");
        if key.is_empty() || reason.len() < 2 {
            return Err("[DESIGN_CARD_BAD_ARG] key 与 reason 都不能为空".into());
        }
        let done = exo::supersede(pool, &ws, &key, &reason).await?;
        Ok(json!({"superseded": done, "key": key, "reason": reason,
                  "hint": if done { "已从注入中移除，历史仍保留在 design-memory.md" } else { "没找到该活跃的 key，先 design_memory_search 确认" }})
            .to_string())
    }
}
