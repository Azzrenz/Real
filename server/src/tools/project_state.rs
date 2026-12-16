//! 项目进度卡（交接班）的工具面：读一次、改一次，都走同一个入口。
//!
//! 为什么要有这个工具，而不是让模型去 edit 那个 Markdown：
//! 手改整份文件有两个必然的坏结果 —— ① 把每轮自动追加的「最近做完」冲掉；
//! ② 顺手"优化"了别人的措辞，改完谁也不知道哪句是原始判断。工具的写入口只碰
//! 语义三段，自动段只读，这是机制上的保证，不靠提示词自觉。

use serde_json::{json, Value};

use crate::agent::memory::cognition;
use crate::mcp::registry::BuiltinTool;

/// 本次调用的工作区：注册表在调用前会注入 `__workspace`（与其它工具同一条通道）。
/// 取不到就让模型显式传 —— 不在这里猜目录，猜错等于把进度卡写到别人项目里。
fn workspace_of(args: &Value) -> String {
    crate::agent::memory::exocortex::resolve_workspace(args)
}

fn list(args: &Value, key: &str) -> Option<Vec<String>> {
    args.get(key).and_then(|v| v.as_array()).map(|a| {
        a.iter()
            .filter_map(|x| x.as_str())
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect()
    })
}

fn render(ws: &str) -> String {
    let v = cognition::view(ws);
    let stale = cognition::staleness(ws);
    let mut out = format!("【项目进度】{}\n", v.path);
    if v.stage.is_empty() {
        out.push_str("现在：（还没写）\n");
    } else {
        out.push_str(&format!("现在：{}\n", v.stage));
    }
    let block = |label: &str, items: &[String]| -> String {
        if items.is_empty() {
            return String::new();
        }
        let mut s = format!("{label}\n");
        for it in items {
            s.push_str(&format!("- {it}\n"));
        }
        s
    };
    out.push_str(&block("最近做完", &v.recent));
    out.push_str(&block("接下来", &v.next));
    out.push_str(&block("规矩与坑", &v.rules));
    for st in stale.iter().take(4) {
        out.push_str(&format!(
            "⚠ 可能过期（{}）：{} ← {}\n",
            if st.reason == "missing" { "文件已不存在" } else { "引用的文件改过" },
            st.text,
            st.path
        ));
    }
    out
}

pub struct ProjectStateTool;

#[async_trait::async_trait]
impl BuiltinTool for ProjectStateTool {
    fn name(&self) -> &'static str {
        "project_state"
    }

    fn description(&self) -> &'static str {
        "读写**项目进度卡**（跨会话的交接班：这个项目现在到哪一步、接下来做什么、有哪些硬约束）。\
         什么时候读：接到一个不熟悉的任务、或用户问「这个项目到哪了」时，先读一次再动手，\
         不要先满仓 grep。什么时候写：一轮实事做完（改了文件、交付了东西）之后更新三段 —— \
         stage 写成阶段（不是流水账）、next 写一两件、rules 写不能违反的约束或试过失败的做法。\
         **不要用 write/edit 去改 .real/cognition.md**：里面的「最近做完」由系统每轮自动追加，\
         手改会把记录冲掉。工具会告诉你哪些条目可能过期（它引用的文件改过了），\
         确认无误后再 rebase=true 清掉标记。返回：当前进度卡的纯文本视图（现在 / 最近做完 / 接下来 / 规矩与坑 / ⚠ 过期提醒），以及本次是否写入或清标记；失败时返回 [PROJECT_STATE_*] 开头的错误码。"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "workspace": {"type": "string", "description": "(可选)项目根；默认取本会话工作区"},
                "stage": {"type": "string", "description": "「现在到哪一步」一句话（≤200 字）。不传=不改"},
                "next": {"type": "array", "items": {"type": "string"}, "description": "「接下来」1–4 条，一行一件"},
                "rules": {"type": "array", "items": {"type": "string"}, "description": "「规矩与坑」：不能违反的约束"},
                "done": {"type": "array", "items": {"type": "string"}, "description": "「已经做好（别再重做）」：做完别动的成果，一行一条，≤10 条"},
                "traps": {"type": "array", "items": {"type": "string"}, "description": "「踩过的坑（别再试）」：试过失败的做法，一行一条，≤10 条"},
                "rebase": {"type": "boolean", "description": "true=我已核对过，清掉「可能过期」标记（只重取文件指纹，不改文本）"}
            }
        })
    }

    fn annotations(&self) -> Value {
        json!({"read_only": false, "destructive": false, "idempotent": false})
    }

    async fn run(&self, args: Value) -> Result<String, String> {
        let ws = workspace_of(&args);
        if ws.is_empty() {
            return Err(
                "[PROJECT_STATE_NO_WORKSPACE] 本会话还没有可用工程根：先让任务落到具体项目目录\
                 （或显式传 workspace），再调用本工具。"
                    .to_string(),
            );
        }
        cognition::ensure(&ws).map_err(|e| format!("[PROJECT_STATE_IO] {}", e))?;

        let stage = args.get("stage").and_then(|v| v.as_str()).map(|x| x.trim().to_string());
        let next = list(&args, "next");
        let rules = list(&args, "rules");
        let done = list(&args, "done");
        let traps = list(&args, "traps");
        let rebase = args.get("rebase").and_then(|v| v.as_bool()).unwrap_or(false);
        let writing = stage.is_some() || next.is_some() || rules.is_some() || done.is_some() || traps.is_some();

        if writing {
            if let Some(st) = &stage {
                if st.chars().count() > 200 {
                    return Err("[PROJECT_STATE_TOO_LONG] stage 最多 200 字：写阶段，不要把整段总结塞进来".into());
                }
            }
            cognition::update_all(&ws, stage.as_deref(), next.as_deref(), rules.as_deref(), done.as_deref(), traps.as_deref())
                .map_err(|e| format!("[PROJECT_STATE_IO] {}", e))?;
        }
        if rebase {
            cognition::refresh_baseline(&ws, true).map_err(|e| format!("[PROJECT_STATE_IO] {}", e))?;
        }

        let mut out = render(&ws);
        if writing {
            let mut what = Vec::new();
            if stage.is_some() { what.push("阶段"); }
            if next.is_some() { what.push("接下来"); }
            if rules.is_some() { what.push("规矩与坑"); }
            if done.is_some() { what.push("已经做好"); }
            if traps.is_some() { what.push("踩过的坑"); }
            out.push_str(&format!("\n已更新：{}\n", what.join(" / ")));
        }
        if rebase {
            out.push_str("\n已清除过期标记（按当前代码重新取样）。\n");
        }
        if !writing && !rebase {
            out.push_str("\n（只读。要更新就带 stage / next / rules 再调一次。）\n");
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("real_pstate_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[tokio::test]
    async fn 工具写入后能读回() {
        let ws = temp_ws("rw");
        let out = ProjectStateTool
            .run(json!({
                "__workspace": ws.to_str().unwrap(),
                "stage": "M2 记忆域",
                "next": ["补过期标记"],
                "rules": ["产物别写进仓库"],
            }))
            .await
            .unwrap();
        assert!(out.contains("M2 记忆域"), "{out}");
        assert!(out.contains("补过期标记"));
        assert!(out.contains("已更新"));

        let read = ProjectStateTool
            .run(json!({ "__workspace": ws.to_str().unwrap() }))
            .await
            .unwrap();
        assert!(read.contains("现在：M2 记忆域"), "{read}");
        assert!(read.contains("只读"), "无参数时应说明是只读");
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[tokio::test]
    async fn 没有工作区时明确报错() {
        let err = ProjectStateTool.run(json!({})).await.unwrap_err();
        assert!(err.starts_with("[PROJECT_STATE_NO_WORKSPACE]"), "{err}");
    }

    #[tokio::test]
    async fn 阶段超长被拒() {
        let ws = temp_ws("long");
        let bad = "长".repeat(201);
        let err = ProjectStateTool
            .run(json!({ "__workspace": ws.to_str().unwrap(), "stage": bad }))
            .await
            .unwrap_err();
        assert!(err.starts_with("[PROJECT_STATE_TOO_LONG]"), "{err}");
        let _ = std::fs::remove_dir_all(&ws);
    }
}
