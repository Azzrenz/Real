//! 本次任务的待办清单（任务级、可监督）：做什么、做到第几步、还差什么。
//!
//! 按会话存（settings 表 `session_todos` = JSON），不写进项目目录：它随任务生灭，
//! 和项目进度卡（周级、跨会话、进项目目录）是两回事，互不污染。

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodoItem {
    pub text: String,
    #[serde(default = "def_status")]
    pub status: String,
}
fn def_status() -> String {
    "todo".into()
}

const KEY: &str = "session_todos";
const MAX_ITEMS: usize = 20;

async fn load_map(pool: &SqlitePool) -> std::collections::HashMap<String, Vec<TodoItem>> {
    crate::db::repos::get_setting(pool, KEY)
        .await
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub async fn list(pool: &SqlitePool, sid: &str) -> Vec<TodoItem> {
    load_map(pool).await.get(sid).cloned().unwrap_or_default()
}

pub async fn set(pool: &SqlitePool, sid: &str, items: Vec<TodoItem>) -> crate::error::AppResult<()> {
    let mut map = load_map(pool).await;
    let clean: Vec<TodoItem> = items
        .into_iter()
        .map(|i| TodoItem {
            text: i.text.trim().chars().take(120).collect::<String>(),
            status: match i.status.as_str() {
                "done" | "doing" if i.status == "done" || i.status == "doing" => i.status.clone(),
                _ => "todo".into(),
            },
        })
        .filter(|i| !i.text.is_empty())
        .take(MAX_ITEMS)
        .collect();
    if clean.is_empty() {
        map.remove(sid);
    } else {
        map.insert(sid.to_string(), clean);
    }
    let raw = serde_json::to_string(&map).unwrap_or_else(|_| "{}".into());
    crate::db::repos::set_setting(pool, KEY, &raw).await
}

/// 一行摘要：「3/7 完成；当前：补测试」
pub fn summary_line(items: &[TodoItem]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let done = items.iter().filter(|i| i.status == "done").count();
    let cur = items
        .iter()
        .find(|i| i.status == "doing")
        .or_else(|| items.iter().find(|i| i.status != "done"))
        .map(|i| i.text.clone())
        .unwrap_or_default();
    if cur.is_empty() {
        format!("{done}/{} 完成（全部完成）", items.len())
    } else {
        format!("{done}/{} 完成；当前：{cur}", items.len())
    }
}

/// 每轮注入：清单本身 + 监督口径（没勾完不许说做完了）。
pub fn render_for_prompt(items: &[TodoItem], cap_chars: usize) -> String {
    if items.is_empty() {
        return String::new();
    }
    let done = items.iter().filter(|i| i.status == "done").count();
    let mut out = format!(
        "【本次待办】{}（用 `todo` 工具更新；没改状态等于没做）\n",
        summary_line(items)
    );
    for it in items.iter().take(16) {
        let mark = match it.status.as_str() {
            "done" => "x",
            "doing" => ">",
            _ => " ",
        };
        out.push_str(&format!("- [{mark}] {}\n", it.text.chars().take(80).collect::<String>()));
    }
    out.push_str("监督：收尾前先对这张表——还有 [ ]/[>] 就别宣称「全部做完」；要做完就把状态勾掉，做不了就明说哪几条没做、为什么。\n");
    if done == items.len() {
        out.push_str("（全部完成，可以收尾）\n");
    }
    out.chars().take(cap_chars).collect()
}
