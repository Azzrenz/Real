//! 记忆域：多轮记忆 + 工作区解析 + 项目画像 + 主题加权/偏好/凭证

pub mod cognition;
pub mod exocortex;
pub mod journal;
pub mod memory;
pub mod project_profile;
pub mod project_registry;
pub mod project_rules;
pub mod theme;
pub mod turn_log;
pub mod turn_digest;
pub mod turn_workflow;
pub mod engram;
pub mod consolidate;
pub mod tool_memory;
pub mod router;
pub mod warmup;
pub mod adaptive;
pub mod facts;
pub mod ralph;
pub mod workspace;
// 兼容层：原 crate::agent::memory::<fn> 的调用点经此可达（memory 子包名与内部
pub use memory::*;
