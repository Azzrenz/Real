//! 技能域（P3）：市场与安装。
//!
//! 技能本体仍是文件式的 `data/skills/<name>/SKILL.md`（读写、增删在 `routes/skills.rs`）；
//! 这里是"从外面拿进来"的那一半：清单、校验、安装、索引。

pub mod market;
