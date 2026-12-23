//! 工具总线：契约驱动、后端兜底

pub mod base;
pub mod cmd_bash;
pub mod cmd_tools;
pub mod cmd_translate;
pub mod verify;
#[allow(dead_code)]
pub mod proc_status;
pub mod contract;
pub mod doc;
pub mod fs_common;
pub mod fs_read;
pub mod fs_write;
// fs_write 的符号均以 `fs_write::X` 显式路径引用（WriteTool/EditTool 等）；
pub use fs_read::*;
// err_text 从 fs_write 下沉到 contract（解 fs_read↔fs_write 循环依赖）——
pub use contract::err_text;
pub mod audit;
pub mod modify;
pub mod ask;
pub mod summary_render;
pub mod web_tools;
pub mod design_memory;
pub mod design_lint;
pub mod project_state;
pub mod computer;
pub mod todo;
pub mod evaluate;
pub mod experience;
pub mod recall_experience;
pub mod search_history;

use crate::mcp::registry::BuiltinTool;
use std::sync::Arc;

pub fn builtins() -> Vec<Arc<dyn BuiltinTool>> {
    let mut v: Vec<Arc<dyn BuiltinTool>> = vec![
        // 文件读 / 写 / 意图式改（模型只说改什么，后端 read→edit→verify）
        Arc::new(fs_read::ReadTool),
        Arc::new(fs_write::WriteTool),
        Arc::new(modify::ModifyTool),
        // 命令执行：默认通道——一切命令 + 管道能完成的都走它
        Arc::new(cmd_tools::RunTool),
        // 设计记忆「外核」：存取项目设计判决（跨会话），工具面与语义层分离
        Arc::new(design_memory::DesignMemoryWriteTool),
        Arc::new(design_memory::DesignMemorySearchTool),
        Arc::new(design_memory::DesignMemoryDistillTool),
        Arc::new(design_memory::DesignMemorySupersedeTool),
        // 确定性设计门：数值合规交给机器，层级/节奏交给 SP-DESIGN 自评
        Arc::new(design_lint::DesignCritiqueTool),
        Arc::new(design_lint::DesignLintTool),
        // 项目进度卡（交接班）：跨会话读 / 写，自动段只读
        Arc::new(project_state::ProjectStateTool),
        // 电脑操作（CUA）：截屏 + 鼠标键盘，设置面板可关
        Arc::new(computer::ComputerTool),
        // 本次任务待办（任务级、可监督）
        Arc::new(todo::TodoTool),
        // 经验库（硬规则命中才旁白注入，不常驻上下文）
        Arc::new(experience::ExperienceTool),
        // 本地经验召回（模型主动判断何时查，不常驻上下文）
        Arc::new(recall_experience::RecallExperienceTool),
        // 旧回合原文包检索（摘要常驻、原文按需）
        Arc::new(search_history::SearchHistoryTool),
        // 评价体系判据与证据覆盖（对标手册 / 经验 / 工作流）；只读、零生成
        Arc::new(evaluate::EvaluateTool),
    ];
    // ── 裁剪出工具面（实现保留，恢复即加回；加回须同步话术与契约测试）──
    for d in crate::domains::registered() {
        v.extend(d.tools());
    }
    v
}
