//! evaluate —— 按需取回「评价体系」判据，并用证据文本算覆盖分。
//! 判据来自 Cubase 手册（功能语义）、工程经验卡、工作流种子；分数只表示证据覆盖，判断仍归模型。

use serde_json::{json, Value};
use crate::mcp::registry::BuiltinTool;

pub struct EvaluateTool;

#[async_trait::async_trait]
impl BuiltinTool for EvaluateTool {
    fn name(&self) -> &'static str {
        "evaluate"
    }

    fn description(&self) -> &'static str {
        "取回与当前任务相关的评价体系判据，并给出证据覆盖率。\n\
         适用：做 DAW 功能、对标 Cubase、验收方案、评审自己做法是否到位。\n\
         goal 写当前任务；evidence 写已经拿到的证据（命令输出、测试结果、对拍数值、文件路径）。\n\
         返回 JSON：verdict / coverage / items（每条含 criteria、verify、status、ref）。\n\
         coverage 只说明哪些维度有证据，不代表方案好坏；仍需逐条自评 blocking/important/polish。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "goal": {"type": "string", "description": "当前任务目标"},
                "evidence": {"type": "string", "description": "已取得的证据文本；留空则只取判据清单"},
                "k": {"type": "integer", "description": "最多返回几条判据，默认 8，上限 16"},
                "scenario": {"type": "string", "description": "可选场景：daw / coding / shell / ui / database / agent / debug / general；空 = 自动推断"},
                "outcome": {"type": "boolean", "description": "本轮结果；给定时返回 reward（覆盖 0.5 + 验证门 0.3 + 结果 0.2）"}
            },
            "required": ["goal"]
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": true, "destructive": false, "idempotent": true})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let goal = args.get("goal").and_then(|v| v.as_str()).unwrap_or("").trim();
        if goal.is_empty() {
            return Err("[EVAL_BAD_GOAL] 必须给 goal（当前任务目标）".into());
        }
        let evidence = args.get("evidence").and_then(|v| v.as_str()).unwrap_or("");
        let k = args.get("k").and_then(|v| v.as_u64()).unwrap_or(8).clamp(1, 16) as usize;
        let scenario = args.get("scenario").and_then(|v| v.as_str()).unwrap_or("").trim();
        let sc = if scenario.is_empty() { crate::agent::eval::detect_scenario(goal) } else { scenario };
        if let Some(outcome) = args.get("outcome").and_then(|v| v.as_bool()) {
            let mut r = crate::agent::eval::reward(goal, sc, evidence, outcome, k);
            crate::agent::eval::enrich(&mut r, goal, sc, evidence).await;
            return Ok(r.to_string());
        }
        Ok(crate::agent::eval::unified(goal, sc, evidence, k).await.to_string())
    }
}
