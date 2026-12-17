//! realGuard：Real 改自己之前的快照 + 编译预检。
//!
//! 目标不是"限制 Agent"，而是让它能把 Real 改坏以后还能退回来：
//! - 每次放行前把源码（不含 target / node_modules / 生成物）复制到 RealData 下的时间戳快照；
//! - 跑一次 cargo check，只有通过的快照才标记为可用回滚点；
//! - 提供 /api/real-guard/rollback 把可用快照覆盖回源码树。

use crate::error::{AppError, AppResult};
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const REPO: &str = "D:\\Real";
const BACKUP_ROOT: &str = "D:\\RealData\\backup\\real-guard";
const SOURCE_DIRS: [&str; 4] = ["server/src", "client/src", "scripts", "client/src-tauri/src"];
const SOURCE_FILES: [&str; 5] = [
    "server/Cargo.toml",
    "server/Cargo.lock",
    "client/package.json",
    "client/package-lock.json",
    "client/tsconfig.json",
];

#[derive(Debug, Serialize)]
pub struct PreflightResult {
    pub ok: bool,
    pub id: String,
    pub snapshot: String,
    pub check: String,
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RollbackReq {
    pub id: String,
}

fn repo() -> PathBuf {
    PathBuf::from(std::env::var("REAL_REPO").unwrap_or_else(|_| REPO.into()))
}

fn backup_root() -> PathBuf {
    PathBuf::from(std::env::var("REAL_GUARD_BACKUP").unwrap_or_else(|_| BACKUP_ROOT.into()))
}

fn stamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    // YYYYMMDD-HHMMSS（UTC）：只含数字和连字符，供 rollback 校验，杜绝路径穿越。
    let s = secs as i64;
    let days = s.div_euclid(86_400);
    let rem = s.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, (rem % 3600) / 60, rem % 60)
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.exists() { return Ok(()); }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let n = name.to_string_lossy();
        // 生成物 / 依赖不进快照：回滚只恢复源码，不把旧 node_modules 盖回来。
        if matches!(n.as_ref(), "target" | "node_modules" | "dist" | ".git" | "models" | ".venv") {
            continue;
        }
        let src = entry.path();
        let dst = to.join(&name);
        if src.is_dir() { copy_tree(&src, &dst)?; }
        else { fs::copy(&src, &dst)?; }
    }
    Ok(())
}

fn cargo_check(root: &Path) -> (bool, String) {
    let exe = std::env::var("REAL_GUARD_CARGO")
        .unwrap_or_else(|_| r"D:\tools\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe".into());
    let output = Command::new(&exe)
        .args(["check", "--manifest-path"])
        .arg(root.join("server").join("Cargo.toml"))
        .env("RUSTUP_HOME", std::env::var("RUSTUP_HOME").unwrap_or_else(|_| r"D:\tools\rustup".into()))
        .output();
    match output {
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stderr);
            let tail: Vec<&str> = text.lines().rev().take(30).collect();
            (o.status.success(), tail.into_iter().rev().collect::<Vec<_>>().join("\n"))
        }
        Err(e) => (false, format!("无法执行 cargo check：{e}")),
    }
}

/// POST /api/real-guard/preflight —— 快照 + 编译预检
pub async fn preflight(_: State<crate::state::AppState>) -> AppResult<Json<Value>> {
    let root = repo();
    if !root.join("server").join("Cargo.toml").exists() {
        return Err(AppError::Validation("找不到 Real 源码目录（REAL_REPO）".into()));
    }
    let id = stamp();
    let dir = backup_root().join(&id);
    fs::create_dir_all(&dir).map_err(|e| AppError::Internal(e.to_string()))?;
    for d in SOURCE_DIRS { let _ = copy_tree(&root.join(d), &dir.join(d)); }
    for f in SOURCE_FILES {
        let src = root.join(f);
        if src.exists() {
            if let Some(parent) = dir.join(f).parent() { let _ = fs::create_dir_all(parent); }
            let _ = fs::copy(src, dir.join(f));
        }
    }
    let (ok, check) = cargo_check(&root);
    fs::write(
        dir.join("snapshot.json"),
        json!({
            "id": id,
            "created_at": chrono_now(),
            "repo": root.to_string_lossy(),
            "check_ok": ok,
            "dirs": SOURCE_DIRS,
            "files": SOURCE_FILES,
        }).to_string(),
    ).map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(Json(json!(PreflightResult {
        ok,
        id: id.clone(),
        snapshot: dir.to_string_lossy().into_owned(),
        check,
        error: if ok { None } else { Some("预检未通过：本次快照不会作为可回滚点，请先把源码修好再放行。".into()) },
    })))
}

/// GET /api/real-guard/snapshots —— 可回滚点列表
pub async fn snapshots() -> AppResult<Json<Value>> {
    let root = backup_root();
    if !root.exists() { return Ok(Json(json!({ "ids": [] }))); }
    let mut ids = Vec::new();
    if let Ok(entries) = fs::read_dir(root) {
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_dir() { continue; }
            if let Ok(raw) = fs::read(p.join("snapshot.json")) {
                if let Ok(v) = serde_json::from_slice::<Value>(&raw) {
                    if v.get("check_ok").and_then(|b| b.as_bool()) == Some(true) {
                        ids.push(p.file_name().unwrap_or_default().to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    ids.sort_by(|a, b| b.cmp(a));
    Ok(Json(json!({ "ids": ids })))
}

/// POST /api/real-guard/rollback —— 把最近一次通过预检的快照覆盖回源码
pub async fn rollback(
    _: State<crate::state::AppState>,
    Json(req): Json<RollbackReq>,
) -> AppResult<Json<Value>> {
    if !req.id.chars().all(|c| c.is_ascii_digit() || c == '-') || req.id.len() > 20 {
        return Err(AppError::Validation("快照 id 非法".into()));
    }
    let dir = backup_root().join(&req.id);
    let manifest: Value = serde_json::from_slice(
        &fs::read(dir.join("snapshot.json")).map_err(|_| AppError::Validation("快照不存在".into()))?,
    ).map_err(|_| AppError::Internal("快照清单损坏".into()))?;
    if manifest.get("check_ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(AppError::Validation("这份快照预检未通过，不能回滚".into()));
    }
    let root = repo();
    for d in SOURCE_DIRS {
        let src = dir.join(d);
        if src.exists() { let _ = copy_tree(&src, &root.join(d)); }
    }
    for f in SOURCE_FILES {
        let src = dir.join(f);
        if src.exists() {
            let dst = root.join(f);
            if let Some(parent) = dst.parent() { let _ = fs::create_dir_all(parent); }
            let _ = fs::copy(src, dst);
        }
    }
    Ok(Json(json!({ "ok": true, "restored": req.id, "snapshot": dir.to_string_lossy() })))
}

fn chrono_now() -> String {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs().to_string()
}
