//! 技能市场（P3）：清单、索引、安装、启停。
//!
//! 技能本体仍是 `data/skills/<name>/SKILL.md` 那套文件式技能（0028 起），
//! 这里只补三件之前没有的事：**来源与校验**、**启停**、**索引**。
//!
//! 三条底线，写在这里免得后人松手：
//!
//! 1. **没有 sha256 不装。** 校验和是"我拿到的就是我审过的那份"的唯一凭据；
//!    允许"无校验安装"等于把这个字段变成装饰。
//! 2. **解压前逐条检查 entry 路径。** 任何 `..`、绝对路径、盘符一律整包拒绝（zip slip）。
//!    这不是洁癖：一个 `../../.env` 的成员就足以改写整台机器上的配置。
//! 3. **先解到临时目录，校验通过再整体改名。** 任何一步失败都不留半成品 ——
//!    半个技能比没有技能更糟，它会被当成本地技能列出来并注入提示词。
//!
//! 另一条不属于本模块但由它引出：技能正文是**外部文本**，注入时必须加围栏
//! （见 `workflow.rs` 里的 `/技能名` 分支）。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::io::Read;
use std::path::{Path, PathBuf};

/// 单包上限：解压后 20MB / 500 个文件。技能是提示词，不该带二进制大件。
const MAX_TOTAL_BYTES: u64 = 20 * 1024 * 1024;
const MAX_FILES: usize = 500;

/// 权限清单：装之前必须摊给用户看的那一屏。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Permissions {
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default)]
    pub write: Vec<String>,
    /// 是否允许执行命令（这是最重的一项：run=true 的技能等于把 shell 交出去）
    #[serde(default)]
    pub run: bool,
    /// 是否访问网络
    #[serde(default)]
    pub net: bool,
}

impl Permissions {
    /// 给界面看的一句话摘要。空权限也要说清楚"它不要什么"。
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.read.is_empty() {
            parts.push(format!("读 {}", self.read.join(", ")));
        }
        if !self.write.is_empty() {
            parts.push(format!("写 {}", self.write.join(", ")));
        }
        if self.run {
            parts.push("执行命令".into());
        }
        if self.net {
            parts.push("联网".into());
        }
        if parts.is_empty() {
            "只读提示词，不碰文件、不执行命令".into()
        } else {
            parts.join(" ｜ ")
        }
    }
}

/// `skill.json`：技能包的自述。除 name/version 外都可缺省。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub summary: String,
    /// 安装源（索引里给的是下载地址；本地包里可空）
    #[serde(default)]
    pub source: String,
    /// 包的 sha256（十六进制，大小写不敏感）
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub permissions: Permissions,
    /// 正文入口，默认 SKILL.md
    #[serde(default = "default_entry")]
    pub entry: String,
}

fn default_entry() -> String {
    "SKILL.md".to_string()
}

pub fn parse_manifest(raw: &str) -> Result<Manifest, String> {
    let mut m: Manifest = serde_json::from_str(raw).map_err(|e| format!("skill.json 解析失败：{e}"))?;
    m.name = m.name.trim().to_string();
    if m.name.is_empty() {
        return Err("skill.json 缺少 name".into());
    }
    if m.entry.trim().is_empty() {
        m.entry = default_entry();
    }
    Ok(m)
}

fn read_manifest(dir: &Path) -> Option<Manifest> {
    let raw = std::fs::read_to_string(dir.join("skill.json")).ok()?;
    parse_manifest(&raw).ok()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

pub fn verify_sha256(bytes: &[u8], expect: &str) -> bool {
    let want = expect.trim().to_ascii_lowercase();
    !want.is_empty() && sha256_hex(bytes) == want
}

/// 成员路径是否安全。**先判再写**：只要有一条不合法，整包拒绝。
fn safe_entry_path(name: &str) -> Result<PathBuf, String> {
    let n = name.replace('\\', "/");
    if n.starts_with('/') || n.contains(':') {
        return Err(format!("包里出现绝对路径：{name}"));
    }
    let mut out = PathBuf::new();
    for seg in n.split('/') {
        match seg {
            "" | "." => continue,
            ".." => return Err(format!("包里出现上跳路径：{name}")),
            s => out.push(s),
        }
    }
    if out.as_os_str().is_empty() {
        return Err("包里出现空路径".into());
    }
    Ok(out)
}

/// 解压到 `dest`（调用方保证 dest 是新建的临时目录）
pub fn extract_zip(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let reader = std::io::Cursor::new(bytes);
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| format!("不是有效的 zip：{e}"))?;
    if zip.len() > MAX_FILES {
        return Err(format!("包内文件过多（{} > {MAX_FILES}）", zip.len()));
    }
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| format!("读取包内第 {i} 项失败：{e}"))?;
        let rel = safe_entry_path(f.name())?;
        total += f.size();
        if total > MAX_TOTAL_BYTES {
            return Err(format!("解压后超过 {} MB 上限", MAX_TOTAL_BYTES / 1024 / 1024));
        }
        let target = dest.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&target).map_err(|e| format!("建目录失败：{e}"))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("建目录失败：{e}"))?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| format!("写入失败：{e}"))?;
        let mut buf = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut buf).map_err(|e| format!("读取失败：{e}"))?;
        std::io::Write::write_all(&mut out, &buf).map_err(|e| format!("写入失败：{e}"))?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct Installed {
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub permissions: Permissions,
}

/// 扫描一个已解压目录，找出正文入口。
///
/// 常见的包会把所有东西套一层顶层目录（`archive-1.2.0/SKILL.md`），这里剥掉那一层；
/// 剥完还找不到就说明这压根不是技能包。
fn find_entry_dir(root: &Path, entry: &str) -> Option<PathBuf> {
    if root.join(entry).is_file() {
        return Some(root.to_path_buf());
    }
    let mut dirs = std::fs::read_dir(root).ok()?.flatten();
    let only = dirs.next()?;
    if dirs.next().is_some() {
        return None;
    }
    let d = only.path();
    if d.is_dir() && d.join(entry).is_file() {
        Some(d)
    } else {
        None
    }
}

/// 安装一个 zip 包。`expect_name` 给了就以它为准（界面填的名字），否则用 skill.json / 目录名。
pub fn install_zip(
    skills_root: &Path,
    zip_bytes: &[u8],
    expect_sha: &str,
    expect_name: Option<&str>,
) -> Result<Installed, String> {
    if !verify_sha256(zip_bytes, expect_sha) {
        return Err(format!(
            "校验不通过：包的 sha256 是 {}，与清单里的 {} 不一致",
            sha256_hex(zip_bytes),
            expect_sha.trim()
        ));
    }
    std::fs::create_dir_all(skills_root).map_err(|e| format!("技能目录不可用：{e}"))?;
    let tmp = skills_root.join(format!(
        ".install-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("建临时目录失败：{e}"))?;

    let result = (|| -> Result<Installed, String> {
        extract_zip(zip_bytes, &tmp)?;
        let mut manifest = read_manifest(&tmp);
        let entry = manifest
            .as_ref()
            .map(|m| m.entry.clone())
            .unwrap_or_else(default_entry);
        let src = find_entry_dir(&tmp, &entry)
            .ok_or_else(|| format!("包里找不到 {entry}（这不像是一个技能包）"))?;
        // 打包时多套一层目录是常态，`skill.json` 通常在里面 —— 外面的找不到就再读里面那份，
        // 否则名字会回落成 "archive-120" 这种目录名。
        if manifest.is_none() {
            manifest = read_manifest(&src);
        }

        let name = expect_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| manifest.as_ref().map(|m| m.name.clone()))
            .or_else(|| src.file_name().map(|s| s.to_string_lossy().to_string()))
            .ok_or_else(|| "无法确定技能名".to_string())?;
        let clean = crate::routes::skills::sanitize_skill_name(&name);
        if clean.is_empty() {
            return Err(format!("技能名「{name}」不能被用作目录名"));
        }
        let dest = skills_root.join(&clean);
        if dest.exists() {
            return Err(format!("技能「{clean}」已存在；先删掉它再装，或换个名字"));
        }
        // 同名文件系统移动：同一分区内 rename 是原子的，半成品不会被看见
        std::fs::rename(&src, &dest).map_err(|e| format!("安装失败：{e}"))?;
        Ok(Installed {
            name: clean,
            version: manifest.as_ref().map(|m| m.version.clone()).unwrap_or_default(),
            sha256: sha256_hex(zip_bytes),
            permissions: manifest.map(|m| m.permissions).unwrap_or_default(),
        })
    })();

    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// 本地包「只审不装」的结果：界面确认弹窗要摊开的全部信息。
#[derive(Debug, Clone, Serialize)]
pub struct PackagePreview {
    pub name: String,
    pub version: String,
    pub summary: String,
    pub sha256: String,
    pub permissions: Permissions,
}

/// 读一个 zip，但一个字节都不落盘：算校验和、找清单与正文，回给界面审。
///
/// 与 `install_zip` 共用「先判路径再读内容」的规矩：预审时就要把 zip-slip 挡掉，
/// 不能等用户点了确认才报错。清单里的 `entry` 决定正文文件名，所以走两遍。
pub fn inspect_zip(zip_bytes: &[u8]) -> Result<PackagePreview, String> {
    let mut manifest: Option<Manifest> = None;
    let mut total: u64 = 0;
    {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))
            .map_err(|e| format!("不是有效的 zip：{e}"))?;
        if zip.len() > MAX_FILES {
            return Err(format!("包内文件过多（{} > {MAX_FILES}）", zip.len()));
        }
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| format!("读取包内第 {i} 项失败：{e}"))?;
            let rel = safe_entry_path(f.name())?;
            total += f.size();
            if total > MAX_TOTAL_BYTES {
                return Err(format!("解压后超过 {} MB 上限", MAX_TOTAL_BYTES / 1024 / 1024));
            }
            let is_manifest = rel
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("skill.json"))
                .unwrap_or(false);
            if is_manifest {
                let mut raw = String::new();
                f.read_to_string(&mut raw)
                    .map_err(|e| format!("读取 skill.json 失败：{e}"))?;
                manifest = parse_manifest(&raw).ok();
            }
        }
    }

    let entry = manifest
        .as_ref()
        .map(|m| m.entry.clone())
        .unwrap_or_else(default_entry);
    let mut has_entry = false;
    let mut fallback = String::new();
    {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))
            .map_err(|e| format!("不是有效的 zip：{e}"))?;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| format!("读取包内第 {i} 项失败：{e}"))?;
            let rel = safe_entry_path(f.name())?;
            if rel.file_name().and_then(|s| s.to_str()) != Some(entry.as_str()) {
                continue;
            }
            has_entry = true;
            let mut raw = String::new();
            let _ = f.read_to_string(&mut raw);
            fallback = raw
                .lines()
                .map(str::trim)
                .find(|l| l.starts_with("# "))
                .map(|l| l.trim_start_matches("# ").trim().to_string())
                .unwrap_or_default();
            if fallback.is_empty() {
                fallback = rel
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
            }
        }
    }
    if !has_entry {
        return Err(format!("包里找不到 {entry}（这不像是一个技能包）"));
    }

    let raw_name = manifest
        .as_ref()
        .map(|m| m.name.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback.as_str());
    let clean = crate::routes::skills::sanitize_skill_name(raw_name);
    if clean.is_empty() {
        return Err("技能包没有可用的名字：在 skill.json 里写 name，或给正文加一级标题".into());
    }
    let (version, summary, permissions) = manifest
        .as_ref()
        .map(|m| (m.version.clone(), m.summary.clone(), m.permissions.clone()))
        .unwrap_or_default();
    Ok(PackagePreview {
        name: clean,
        version,
        summary,
        sha256: sha256_hex(zip_bytes),
        permissions,
    })
}

// ── 索引（市场列表）──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketItem {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub permissions: Permissions,
}

#[derive(Debug, Deserialize)]
struct MarketFile {
    #[serde(default)]
    items: Vec<MarketItem>,
}

/// 索引来源：`REAL_SKILL_MARKET_URL`（http）> `data/skills/market.json`（本地文件）> 无。
///
/// 没有内置"官方商店"是有意的：这个项目单机运行，编一份假目录只会让界面好看、点下去失败。
/// 没有索引时接口返回空列表 + 一句怎么配 —— 诚实，也够用。
pub async fn load_index(skills_root: &Path) -> (String, Vec<MarketItem>, String) {
    if let Ok(url) = std::env::var("REAL_SKILL_MARKET_URL") {
        let url = url.trim().to_string();
        if !url.is_empty() {
            match reqwest::get(&url).await {
                Ok(resp) => match resp.json::<MarketFile>().await {
                    Ok(f) => return (url, f.items, String::new()),
                    Err(e) => return (url.clone(), Vec::new(), format!("索引解析失败：{e}")),
                },
                Err(e) => return (url.clone(), Vec::new(), format!("索引拉取失败：{e}")),
            }
        }
    }
    let local = skills_root.join("market.json");
    if local.is_file() {
        match std::fs::read_to_string(&local) {
            Ok(raw) => match serde_json::from_str::<MarketFile>(&raw) {
                Ok(f) => return (local.display().to_string(), f.items, String::new()),
                Err(e) => return (local.display().to_string(), Vec::new(), format!("market.json 解析失败：{e}")),
            },
            Err(e) => return (local.display().to_string(), Vec::new(), format!("market.json 读取失败：{e}")),
        }
    }
    (
        String::new(),
        Vec::new(),
        "还没有索引：把 market.json 放到技能目录下，或设置 REAL_SKILL_MARKET_URL".to_string(),
    )
}

/// 安装记录（没有记录 = 手工创建或旧版本留下的技能）
#[derive(Debug, Clone, Serialize)]
pub struct StateRow {
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub source: String,
    pub enabled: bool,
    pub installed_at: String,
}

/// 读全部启停状态。
///
/// **不许把读失败折成空表**：空表在语义上等于"所有技能都是默认开"，
/// 一个被用户关掉的技能会因为一次数据库抖动被悄悄重新注入。
pub async fn list_state(pool: &SqlitePool) -> crate::error::AppResult<Vec<StateRow>> {
    let rows: Vec<(String, String, String, String, i64, String)> = sqlx::query_as(
        "SELECT name, version, sha256, source, enabled, installed_at FROM skill_state ORDER BY installed_at DESC",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(name, version, sha256, source, enabled, installed_at)| StateRow {
            name,
            version,
            sha256,
            source,
            enabled: enabled != 0,
            installed_at,
        })
        .collect())
}

/// 单个技能是否启用。没记录 = 老技能，默认开（不能让升级把已有技能全关掉）；
/// 但**查询失败**不能借用这个默认值 —— 那等于替用户把开关掰回去。
pub async fn is_enabled(pool: &SqlitePool, name: &str) -> crate::error::AppResult<bool> {
    let v: Option<i64> = sqlx::query_scalar("SELECT enabled FROM skill_state WHERE name = ?1")
        .bind(name)
        .fetch_optional(pool)
        .await?;
    Ok(v.map(|x| x != 0).unwrap_or(true))
}

pub async fn set_enabled(pool: &SqlitePool, name: &str, enabled: bool) -> AppResultLike {
    sqlx::query(
        "INSERT INTO skill_state (name, enabled, installed_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(name) DO UPDATE SET enabled = ?2",
    )
    .bind(name)
    .bind(if enabled { 1 } else { 0 })
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn record_install(pool: &SqlitePool, it: &Installed, source: &str) -> AppResultLike {
    sqlx::query(
        "INSERT INTO skill_state (name, version, sha256, source, enabled, installed_at)
         VALUES (?1, ?2, ?3, ?4, 1, ?5)
         ON CONFLICT(name) DO UPDATE SET version = ?2, sha256 = ?3, source = ?4, enabled = 1",
    )
    .bind(&it.name)
    .bind(&it.version)
    .bind(&it.sha256)
    .bind(source)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

type AppResultLike = Result<(), String>;

/// 界面用的合并视图：索引项 + 是否已装/已开
pub fn merge(pool_state: &[StateRow], items: Vec<MarketItem>) -> Vec<serde_json::Value> {
    items
        .into_iter()
        .map(|it| {
            let st = pool_state.iter().find(|s| s.name == it.name);
            serde_json::json!({
                "name": it.name,
                "version": it.version,
                "summary": it.summary,
                "source": it.source,
                "sha256": it.sha256,
                "permissions": it.permissions,
                "permission_text": it.permissions.summary(),
                "installed": st.is_some(),
                "enabled": st.map(|s| s.enabled).unwrap_or(false),
            })
        })
        .collect()
}

#[cfg(test)]
mod market_tests {
    use super::*;
    use std::io::Write;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("skillm_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            let opts: zip::write::SimpleFileOptions = Default::default();
            for (name, body) in files {
                w.start_file(*name, opts).unwrap();
                w.write_all(body.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        buf
    }

    #[test]
    fn manifest_requires_a_name() {
        assert!(parse_manifest(r#"{"version":"1"}"#).is_err());
        let m = parse_manifest(r#"{"name":"归档","version":"1.0.0"}"#).unwrap();
        assert_eq!(m.entry, "SKILL.md", "入口默认值必须补齐，否则解压后找不到正文");
    }

    #[test]
    fn permissions_read_as_a_sentence() {
        let p = Permissions {
            read: vec!["**/*".into()],
            write: vec!["归档/**".into()],
            run: true,
            net: false,
        };
        let s = p.summary();
        assert!(s.contains("读") && s.contains("写") && s.contains("执行命令"));
        assert!(!Permissions::default().summary().is_empty(), "空权限也要有一句话");
    }

    #[test]
    fn sha_mismatch_is_rejected_and_leaves_nothing() {
        let root = tmp("sha");
        let z = zip_of(&[("SKILL.md", "# x")]);
        let err = install_zip(&root, &z, "deadbeef", None).unwrap_err();
        assert!(err.contains("校验不通过"), "{err}");
        let left: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().collect();
        assert!(left.is_empty(), "校验失败不许留下任何目录：{left:?}");
    }

    #[test]
    fn zip_slip_is_rejected() {
        let root = tmp("slip");
        let z = zip_of(&[("../../evil.txt", "pwn")]);
        let sha = sha256_hex(&z);
        let err = install_zip(&root, &z, &sha, None).unwrap_err();
        assert!(err.contains("上跳路径") || err.contains("绝对路径"), "{err}");
        let left: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().collect();
        assert!(left.is_empty());
    }

    #[test]
    fn installs_and_flattens_the_wrapper_dir() {
        let root = tmp("ok");
        let z = zip_of(&[
            ("archive-1.2.0/SKILL.md", "# 归档\n\n按月归档。"),
            ("archive-1.2.0/skill.json", r#"{"name":"归档","version":"1.2.0","permissions":{"write":["**/*"]}}"#),
        ]);
        let sha = sha256_hex(&z);
        let it = install_zip(&root, &z, &sha, None).unwrap();
        assert_eq!(it.name, "归档");
        assert_eq!(it.version, "1.2.0");
        assert!(root.join("归档").join("SKILL.md").is_file(), "套层要被剥掉");
        assert!(it.permissions.write.contains(&"**/*".to_string()));
        // 重复安装必须被拦（不做静默覆盖）
        assert!(install_zip(&root, &z, &sha, None).is_err());
    }

    #[test]
    fn package_without_skill_md_is_rejected() {
        let root = tmp("noentry");
        let z = zip_of(&[("readme.txt", "hi")]);
        let sha = sha256_hex(&z);
        let err = install_zip(&root, &z, &sha, None).unwrap_err();
        assert!(err.contains("SKILL.md"), "{err}");
    }

    #[test]
    fn inspect_reads_manifest_without_writing_anything() {
        let z = zip_of(&[
            ("归档/SKILL.md", "# 归档\n\n按月归档。"),
            (
                "归档/skill.json",
                r#"{"name":"归档","version":"1.2.0","summary":"按月归档","permissions":{"write":["归档/**"],"run":true}}"#,
            ),
        ]);
        let p = inspect_zip(&z).unwrap();
        assert_eq!(p.name, "归档");
        assert_eq!(p.version, "1.2.0");
        assert_eq!(p.sha256, sha256_hex(&z), "预审的校验和必须等于真正安装时算的");
        assert!(p.permissions.run && !p.permissions.write.is_empty());
        assert!(p.permissions.summary().contains("执行命令"));
    }

    #[test]
    fn inspect_falls_back_to_h1_and_readonly_permissions() {
        let z = zip_of(&[("SKILL.md", "# 重启排障\n\n先看日志。")]);
        let p = inspect_zip(&z).unwrap();
        assert_eq!(p.name, "重启排障", "没有 skill.json 时用一级标题当名字");
        assert!(p.permissions.summary().contains("只读提示词"));
    }

    #[test]
    fn inspect_rejects_bad_packages_before_any_install() {
        assert!(inspect_zip(b"not a zip").unwrap_err().contains("zip"));
        assert!(inspect_zip(&zip_of(&[("readme.txt", "hi")]))
            .unwrap_err()
            .contains("SKILL.md"));
        assert!(inspect_zip(&zip_of(&[("../../evil.txt", "pwn")]))
            .unwrap_err()
            .contains("上跳路径"));
    }

    #[tokio::test]
    async fn enable_state_defaults_to_on_for_legacy_skills() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        assert!(is_enabled(&pool, "从来没记录过的技能").await.unwrap(), "老技能默认开");
        set_enabled(&pool, "x", false).await.unwrap();
        assert!(!is_enabled(&pool, "x").await.unwrap());
        set_enabled(&pool, "x", true).await.unwrap();
        assert!(is_enabled(&pool, "x").await.unwrap());
    }

    /// 读不到状态表时不能返回"空"，否则被关掉的技能会因一次抖动重新注入。
    #[tokio::test]
    async fn state_reads_surface_errors_instead_of_defaulting() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("DROP TABLE skill_state").execute(&pool).await.unwrap();
        assert!(list_state(&pool).await.is_err(), "空表 ≠ 读失败");
        assert!(is_enabled(&pool, "x").await.is_err(), "不能借「老技能默认开」掩掉读失败");
    }
}
