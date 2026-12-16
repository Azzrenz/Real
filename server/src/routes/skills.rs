//! 技能系统（0028）：SKILL.md 文件式技能，一个技能一个目录。

use crate::error::{AppError, AppResult};
use serde::Deserialize;
use serde_json::{json, Value};
use axum::extract::{Path as AxumPath, State};
use axum::Json;
use std::path::PathBuf;

/// 技能根目录：专门文件夹 data/skills（运行时可增删；REAL_SKILLS_ROOT 可覆盖）
pub fn skills_root() -> PathBuf {
    if let Ok(r) = std::env::var("REAL_SKILLS_ROOT") {
        if !r.trim().is_empty() {
            return PathBuf::from(r);
        }
    }
    crate::path::data_root::skills_dir()
}

/// 目录名消毒：只留 字母/数字/中文/连字符/下划线，防路径逃逸
pub fn sanitize_skill_name(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
        .filter(|c| (*c as u32) < 0x2E80 || (*c as u32) >= 0x4E00 || c.is_alphanumeric())
        .collect::<String>()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || (*c as u32) >= 0x2E80)
        .collect()
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SkillEntry {
    pub name: String,
    pub description: String,
    /// 分类（架构 / UI / 工程 / 排障 / 应用…）：技能归属的领域，列表显示为标题前缀。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// 正文要点（## / ### 标题，去掉 markdown 符号，最多 6 条）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// 装上了但可以关掉：关掉 = 不注入、不出现在索引里，文件一个字不动。
    pub enabled: bool,
}

/// 抽导语：H1 之后到首个二级标题为止的段落，去 `>` 与 `**`，超 400 字截断。
fn extract_summary(body: &str) -> String {
    let mut seen_h1 = false;
    let mut buf: Vec<String> = Vec::new();
    for line in body.lines() {
        let t = line.trim();
        if !seen_h1 {
            if t.starts_with("# ") {
                seen_h1 = true;
            }
            continue;
        }
        if t.starts_with('#') {
            break;
        }
        if t.is_empty() {
            continue;
        }
        buf.push(
            t.trim_start_matches('>')
                .replace("**", "")
                .trim()
                .to_string(),
        );
    }
    let s = buf.join("\n");
    let s = s.trim();
    if s.chars().count() > 400 {
        let mut out: String = s.chars().take(400).collect();
        out.push('…');
        out
    } else {
        s.to_string()
    }
}

/// 从正文抽要点：取 ## / ### 标题行，去 markdown 符号（* ` #），最多 max 条。
fn extract_outline(body: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in body.lines() {
        let t = line.trim();
        let rest = match t.strip_prefix("## ").or_else(|| t.strip_prefix("### ")) {
            Some(r) => r,
            None => continue,
        };
        let s = rest
            .replace(['*', '`', '#'], "")
            .trim()
            .to_string();
        if s.is_empty() {
            continue;
        }
        out.push(s);
        if out.len() >= max {
            break;
        }
    }
    out
}

/// 解析 SKILL.md：frontmatter（--- 包裹的 name/description/category）+ 正文。
pub fn parse_skill_md(raw: &str) -> (String, String, String, String) {
    let mut name = String::new();
    let mut description = String::new();
    let mut category = String::new();
    let mut body = raw.to_string();
    let t = raw.trim_start();
    if let Some(rest) = t.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            let fm = &rest[..end];
            body = rest[end + 4..].trim_start_matches(['\n', '\r']).to_string();
            for line in fm.lines() {
                if let Some(v) = line.strip_prefix("name:") {
                    name = v.trim().to_string();
                } else if let Some(v) = line.strip_prefix("description:") {
                    description = v.trim().to_string();
                } else if let Some(v) = line.strip_prefix("category:") {
                    category = v.trim().to_string();
                }
            }
        }
    }
    // 没有 frontmatter 的技能（市场装的包、手写的 md）不该因此变成"不存在"：
    // 退回一级标题当名字，再退回第一段当描述。
    if name.trim().is_empty() {
        for line in body.lines() {
            let t = line.trim();
            if let Some(h) = t.strip_prefix('#') {
                let h = h.trim_start_matches('#').trim();
                if !h.is_empty() {
                    name = h.to_string();
                    break;
                }
            }
        }
    }
    if description.trim().is_empty() {
        for line in body.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t.starts_with("<!--") {
                continue;
            }
            description = t.chars().take(120).collect();
            break;
        }
    }
    (name, description, category, body)
}

fn skill_file(name: &str) -> AppResult<PathBuf> {
    let n = sanitize_skill_name(name);
    if n.is_empty() {
        return Err(AppError::Validation("技能名不能为空".into()));
    }
    Ok(skills_root().join(&n).join("SKILL.md"))
}

/// GET /api/skills —— 技能目录清单（薄索引：name + description）
pub async fn list_skills(State(state): State<crate::state::AppState>) -> AppResult<Json<Value>> {
    let root = skills_root();
    let mut skills = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            let f = e.path().join("SKILL.md");
            if let Ok(raw) = std::fs::read_to_string(&f) {
                let (name, description, category, body) = parse_skill_md(&raw);
                if !name.is_empty() {
                    // 开启判定只有一处：market::is_enabled（老技能/手工创建的默认开）；
                    // 读不出来就按"关"报，宁可少显示，也不冒充用户把开关掰回去。
                    let enabled = crate::skills::market::is_enabled(&state.pool, &name)
                        .await
                        .unwrap_or_else(|e| {
                            tracing::warn!(skill = %name, error = %e, "技能开关读取失败，界面按「关」显示");
                            false
                        });
                    skills.push(SkillEntry {
                        outline: extract_outline(&body, 12),
                        summary: extract_summary(&body),
                        name,
                        description,
                        category,
                        enabled,
                    });
                }
            }
        }
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Json(json!({ "skills": skills })))
}

/// 读单个技能全文（编排注入用）：命中返回 Some((name, description, body))
pub fn load_skill_text(name: &str) -> Option<String> {
    let f = skill_file(name).ok()?;
    std::fs::read_to_string(f).ok()
}

/// GET /api/skills/{name}/raw —— 技能全文（技能详情独立窗口渲染用）。
pub async fn skill_raw(AxumPath(name): AxumPath<String>) -> AppResult<Json<Value>> {
    let text = load_skill_text(&name)
        .ok_or_else(|| AppError::NotFound(format!("技能「{name}」不存在")))?;
    Ok(Json(json!({ "name": name, "text": text })))
}

#[derive(Debug, Deserialize)]
pub struct SkillBody {
    pub name: String,
    pub description: String,
    pub prompt: String,
    /// 分类（可选）：架构 / UI / 工程 / 排障 / 应用… 未填则不写入 frontmatter
    #[serde(default)]
    pub category: Option<String>,
    /// 并入目标（可选，09-10 沉淀候选写入）：给了就追加到该技能 SKILL.md 末尾一节，
    #[serde(default)]
    pub merge_into: Option<String>,
}

/// POST /api/skills —— 添加技能（写 skills\<name>\SKILL.md）
pub async fn create_skill(
    AxumPath(_ws): AxumPath<()>,
    Json(req): Json<SkillBody>,
) -> AppResult<Json<Value>> {
    let _ = _ws;
    let name = sanitize_skill_name(&req.name);
    if name.is_empty() {
        return Err(AppError::Validation("技能名不能为空（字母/数字/中文/-/_）".into()));
    }
    if req.prompt.trim().is_empty() {
        return Err(AppError::Validation("技能正文（工作流话术）不能为空".into()));
    }
    let dir = skills_root().join(&name);
    std::fs::create_dir_all(&dir).map_err(|e| AppError::Internal(format!("创建技能目录失败: {e}")))?;
    // 分类写进 frontmatter（技能自带归属领域，列表按它做标题前缀；未填就不写这一行）
    let cat = req
        .category
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let cat_line = if cat.is_empty() {
        String::new()
    } else {
        format!("category: {cat}\n")
    };
    let md = format!(
        "---\nname: {}\ndescription: {}\n{cat_line}---\n\n{}\n",
        name,
        req.description.trim(),
        req.prompt.trim()
    );
    std::fs::write(dir.join("SKILL.md"), md)
        .map_err(|e| AppError::Internal(format!("写入 SKILL.md 失败: {e}")))?;
    Ok(Json(json!({"ok": true, "name": name})))
}

/// 按 frontmatter name 定位技能目录（目录名可能与 name 不一致，逐个解析匹配）
fn skill_dir_by_name(name: &str) -> Option<PathBuf> {
    let root = skills_root();
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(p.join("SKILL.md")) {
                let (n, _, _, _) = parse_skill_md(&raw);
                if n == name {
                    return Some(p);
                }
            }
        }
    }
    // 兜底：目录名恰等于 name
    let d = root.join(sanitize_skill_name(name));
    if d.is_dir() {
        Some(d)
    } else {
        None
    }
}

/// 只替换 frontmatter 段里的 name 行（保留其余字段与正文原文，不重建文件）
fn rewrite_frontmatter_name(raw: &str, new: &str) -> String {
    let mut out = String::new();
    let mut in_fm = false;
    let mut fm_done = false;
    let mut replaced = false;
    for (i, line) in raw.lines().enumerate() {
        if i == 0 && line.trim() == "---" {
            in_fm = true;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fm {
            if line.trim() == "---" {
                in_fm = false;
                fm_done = true;
                out.push_str(line);
                out.push('\n');
                continue;
            }
            if !replaced && line.starts_with("name:") {
                out.push_str(&format!("name: {new}\n"));
                replaced = true;
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    let _ = fm_done;
    if !replaced {
        // 无 frontmatter name → 在文件头补一段最小 frontmatter
        return format!("---\nname: {new}\n---\n\n{raw}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_only_touches_frontmatter_name() {
        let raw = "---\nname: old\ndescription: 说明保持\n---\n\n正文里的 name: old 不该被动\n";
        let out = rewrite_frontmatter_name(raw, "new");
        assert!(out.contains("name: new"), "frontmatter name 应被替换");
        assert!(out.contains("description: 说明保持"), "其余 frontmatter 字段应保留");
        assert!(out.contains("正文里的 name: old 不该被动"), "正文不得被改");
    }

    #[test]
    fn rename_adds_frontmatter_when_missing() {
        let out = rewrite_frontmatter_name("纯正文没有 frontmatter", "new");
        assert!(out.starts_with("---\nname: new\n---\n\n纯正文没有 frontmatter"));
    }

    #[test]
    fn outline_takes_h2_h3_and_skips_h1() {
        // 一级标题是技能名（"# 自进化飞轮"），不算要点；## / ### 才是"它会做什么"
        let body = "# 自进化飞轮\n\n## 何时用\n\n正文\n\n### 输入\n\n## 流程（严格按顺序）\n";
        assert_eq!(
            extract_outline(body, 6),
            vec!["何时用".to_string(), "输入".to_string(), "流程（严格按顺序）".to_string()]
        );
    }

    #[test]
    fn outline_strips_markdown_and_respects_cap() {
        let body = "## **粗体** 与 `代码`\n## 二\n## 三\n## 四\n";
        let v = extract_outline(body, 2);
        assert_eq!(v, vec!["粗体 与 代码".to_string(), "二".to_string()]);
    }

    #[test]
    fn sanitize_rejects_path_escape() {
        assert_eq!(sanitize_skill_name("../../etc/passwd"), "etcpasswd");
        assert_eq!(sanitize_skill_name("  my skill! "), "myskill");
    }
}

#[derive(Debug, Deserialize)]
pub struct RenameBody {
    pub new_name: String,
}

/// POST /api/skills/{name}/rename —— 改名：目录名 + frontmatter name 同步
pub async fn rename_skill(
    AxumPath(name): AxumPath<String>,
    Json(req): Json<RenameBody>,
) -> AppResult<Json<Value>> {
    let new = sanitize_skill_name(&req.new_name);
    if new.is_empty() {
        return Err(AppError::Validation("新技能名不能为空（字母/数字/中文/-/_）".into()));
    }
    if new == name {
        return Ok(Json(json!({ "ok": true, "name": new })));
    }
    let dir = skill_dir_by_name(&name)
        .ok_or_else(|| AppError::Validation(format!("技能「{name}」不存在")))?;
    let target = skills_root().join(&new);
    if target.exists() {
        return Err(AppError::Validation(format!("已存在同名技能「{new}」")));
    }
    std::fs::rename(&dir, &target)
        .map_err(|e| AppError::Internal(format!("重命名失败: {e}")))?;
    let f = target.join("SKILL.md");
    if let Ok(raw) = std::fs::read_to_string(&f) {
        let _ = std::fs::write(&f, rewrite_frontmatter_name(&raw, &new));
    }
    Ok(Json(json!({ "ok": true, "name": new })))
}

/// 在系统文件管理器中打开目录（跨平台：explorer / open / xdg-open）
fn open_in_explorer(dir: &std::path::Path) -> AppResult<()> {
    let prog = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(prog)
        .arg(dir)
        .spawn()
        .map_err(|e| AppError::Internal(format!("打开文件夹失败: {e}")))?;
    Ok(())
}

/// POST /api/skills/{name}/open —— 打开该技能所在目录
pub async fn open_skill_dir(AxumPath(name): AxumPath<String>) -> AppResult<Json<Value>> {
    let dir = skill_dir_by_name(&name)
        .ok_or_else(|| AppError::Validation(format!("技能「{name}」不存在")))?;
    open_in_explorer(&dir)?;
    Ok(Json(json!({ "ok": true, "path": dir.to_string_lossy() })))
}

/// DELETE /api/skills/{name} —— 删除技能目录
pub async fn delete_skill(
    AxumPath(name): AxumPath<String>,
) -> AppResult<Json<Value>> {
    // 列表给的是 frontmatter name，按它定位真实目录（目录名可能与之不一致）
    if let Some(dir) = skill_dir_by_name(&name) {
        std::fs::remove_dir_all(&dir)
            .map_err(|e| AppError::Internal(format!("删除技能失败: {e}")))?;
    }
    Ok(Json(json!({"ok": true})))
}

/// POST /api/skills/absorb —— 沉淀候选一键落盘（09-10 用户：预览卡要能写入）。
pub async fn absorb_candidate(Json(req): Json<SkillBody>) -> AppResult<Json<Value>> {
    let v = write_absorbed_skill(
        &req.name,
        &req.description,
        &req.prompt,
        req.category.as_deref(),
        req.merge_into.as_deref(),
    )?;
    Ok(Json(v))
}

/// 沉淀候选的**落盘实现**（absorb 路由与养成层「采纳」共用，两条路不许各写一份）。
///
/// 两条兜底：
/// 1. **绝不覆盖已有技能**。同名技能已存在时按"追加一段"处理——覆盖等于把用户
///    写了很久的工作流删掉，而沉淀只是一条新经验。
/// 2. **同一段不追加第二次**。重试、双击、状态回写失败后的再点，都不会把同一段
///    经验复制两遍（`## <名字>` 已存在即视为已完成）。
///
/// 返回 `{ok, created}`（新建）、`{ok, merged_into}`（追加/并入）或
/// `{ok, merged_into, already:true}`（这一段已经在里面了）。
pub fn write_absorbed_skill(
    raw_name: &str,
    description: &str,
    prompt: &str,
    category: Option<&str>,
    merge_into: Option<&str>,
) -> AppResult<Value> {
    write_absorbed_skill_at(&skills_root(), raw_name, description, prompt, category, merge_into)
}

/// 同上，但**显式给根目录**：测试用临时目录跑真写盘，不碰用户的技能库。
pub fn write_absorbed_skill_at(
    root: &std::path::Path,
    raw_name: &str,
    description: &str,
    prompt: &str,
    category: Option<&str>,
    merge_into: Option<&str>,
) -> AppResult<Value> {
    let name = sanitize_skill_name(raw_name);
    if name.is_empty() {
        return Err(AppError::Validation("技能名不能为空（字母/数字/中文/-/_）".into()));
    }
    if prompt.trim().is_empty() {
        return Err(AppError::Validation("沉淀正文（summary+证据）不能为空".into()));
    }
    let explicit = merge_into
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(sanitize_skill_name)
        .filter(|t| !t.is_empty());
    // 没指定并入目标时，"同名技能"就是目标（存在则追加、不存在则新建）
    let target_dir = explicit.clone().unwrap_or_else(|| name.clone());
    let p = root.join(&target_dir).join("SKILL.md");

    if p.exists() {
        let raw = std::fs::read_to_string(&p)
            .map_err(|e| AppError::Internal(format!("读取目标技能失败: {e}")))?;
        let heading = format!("## {name}");
        if raw.lines().any(|l| l.trim() == heading) {
            return Ok(serde_json::json!({
                "ok": true, "merged_into": target_dir, "already": true
            }));
        }
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&p)
            .map_err(|e| AppError::Internal(format!("打开目标技能失败: {e}")))?;
        writeln!(f, "\n{heading}\n\n{}\n", prompt.trim())
            .map_err(|e| AppError::Internal(format!("追加失败: {e}")))?;
        return Ok(serde_json::json!({ "ok": true, "merged_into": target_dir }));
    }
    if explicit.is_some() {
        return Err(AppError::Validation(format!("并入目标技能不存在: {target_dir}")));
    }

    let dir = root.join(&name);
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::Internal(format!("创建技能目录失败: {e}")))?;
    let cat = category.unwrap_or("").trim();
    let cat_line = if cat.is_empty() { String::new() } else { format!("category: {cat}\n") };
    let md = format!(
        "---\nname: {name}\ndescription: {}\n{cat_line}---\n\n{}\n",
        description.trim(),
        prompt.trim()
    );
    std::fs::write(dir.join("SKILL.md"), md)
        .map_err(|e| AppError::Internal(format!("写入 SKILL.md 失败: {e}")))?;
    Ok(serde_json::json!({ "ok": true, "created": name }))
}

// ── 技能市场（P3）──

/// 停用名单：注入侧要一次拿到，避免逐个查库。
///
/// 返回 `Err` 时调用方**必须当作"读不到"处理**（本轮不注入技能），
/// 不能当成"没有停用的"——那会把用户关掉的技能重新塞回提示词。
pub async fn disabled_names(
    pool: &sqlx::SqlitePool,
) -> AppResult<std::collections::HashSet<String>> {
    Ok(crate::skills::market::list_state(pool)
        .await?
        .into_iter()
        .filter(|s| !s.enabled)
        .map(|s| s.name)
        .collect())
}

/// 界面选中的本地技能包：base64 只是把文件搬到本机服务端的编码，不是新的安装来源。
#[derive(Debug, Deserialize)]
pub struct InspectLocalReq {
    pub bytes_base64: String,
}

/// POST /api/skills/inspect-local —— 只看不装，返回权限清单与校验和
pub async fn inspect_local(Json(req): Json<InspectLocalReq>) -> AppResult<Json<Value>> {
    let bytes = decode_package_bytes(&req.bytes_base64)?;
    let p = crate::skills::market::inspect_zip(&bytes).map_err(AppError::Validation)?;
    Ok(Json(json!({
        "ok": true,
        "name": p.name,
        "version": p.version,
        "summary": p.summary,
        "sha256": p.sha256,
        "permissions": p.permissions,
        "permission_text": p.permissions.summary(),
    })))
}

fn decode_package_bytes(raw: &str) -> AppResult<Vec<u8>> {
    use base64::Engine;
    // 明文上限 20MB（与解压上限一致），base64 会膨胀约 4/3
    const MAX: usize = 20 * 1024 * 1024 * 4 / 3 + 1024;
    if raw.len() > MAX {
        return Err(AppError::Validation("技能包超过 20 MB 上限".into()));
    }
    base64::engine::general_purpose::STANDARD
        .decode(raw.as_bytes())
        .map_err(|e| AppError::Validation(format!("文件内容编码不合法：{e}")))
}

/// GET /api/skills/market —— 索引（可配 URL 或本地 market.json）+ 已装状态
pub async fn market_index(
    State(state): State<crate::state::AppState>,
) -> AppResult<Json<Value>> {
    let root = skills_root();
    let (source, items, hint) = crate::skills::market::load_index(&root).await;
    let states = crate::skills::market::list_state(&state.pool).await?;
    Ok(Json(json!({
        "source": source,
        "hint": hint,
        // 绝对路径要给出来：只说"放到技能目录下"，用户还得自己去找目录在哪
        "market_path": root.join("market.json").display().to_string(),
        "skills_root": root.display().to_string(),
        "items": crate::skills::market::merge(&states, items),
    })))
}

#[derive(Debug, Deserialize)]
pub struct InstallReq {
    /// 远程包地址（与 path 二选一）
    #[serde(default)]
    pub url: Option<String>,
    /// 本地 zip 路径（与 url 二选一）
    #[serde(default)]
    pub path: Option<String>,
    /// 必填：没有校验和就不装
    pub sha256: String,
    /// 装成什么名字（缺省取 skill.json / 顶层目录名）
    #[serde(default)]
    pub name: Option<String>,
    /// 界面选中的本地包内容（base64）。与 url / path 三选一，服务端重算校验和。
    #[serde(default)]
    pub bytes_base64: Option<String>,
    /// 用户在界面上看过权限清单并点了确认。
    /// 服务端拦一道不是多此一举：脚本直接打接口时，这道门是唯一会说话的。
    #[serde(default)]
    pub confirm_permissions: bool,
}

/// POST /api/skills/install
pub async fn install_skill(
    State(state): State<crate::state::AppState>,
    Json(req): Json<InstallReq>,
) -> AppResult<Json<Value>> {
    if req.sha256.trim().is_empty() {
        return Err(AppError::Validation("缺少 sha256：没有校验和的包不装".into()));
    }
    if !req.confirm_permissions {
        return Err(AppError::Validation(
            "安装前必须确认权限清单（confirm_permissions=true）：技能正文会被注入提示词，\
             写/执行类权限等于把目录与命令交给它"
                .into(),
        ));
    }
    let local = req
        .bytes_base64
        .as_deref()
        .map(decode_package_bytes)
        .transpose()?;
    let bytes = if let Some(b) = local {
        // 「界面审过的那份」必须就是「真正装上的那份」：服务端自己重算，不看客户端自称。
        if !crate::skills::market::verify_sha256(&b, &req.sha256) {
            return Err(AppError::Validation(format!(
                "包内容与预览时不一致：现在是 {}，预览是 {}",
                crate::skills::market::sha256_hex(&b),
                req.sha256.trim()
            )));
        }
        b
    } else if let Some(u) = req.url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        let resp = reqwest::get(u)
            .await
            .map_err(|e| AppError::Validation(format!("下载失败：{e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::Validation(format!("下载失败：HTTP {}", resp.status())));
        }
        resp.bytes()
            .await
            .map_err(|e| AppError::Validation(format!("下载内容读取失败：{e}")))?
            .to_vec()
    } else if let Some(p) = req.path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        std::fs::read(p).map_err(|e| AppError::Validation(format!("读取本地包失败：{e}")))?
    } else {
        return Err(AppError::Validation("url 与 path 必须给一个".into()));
    };

    let root = skills_root();
    let it = crate::skills::market::install_zip(&root, &bytes, &req.sha256, req.name.as_deref())
        .map_err(AppError::Validation)?;
    let source = if let Some(p) = req.path.as_deref() {
        p
    } else if req.bytes_base64.is_some() {
        "本地导入"
    } else {
        req.url.as_deref().unwrap_or("")
    };
    crate::skills::market::record_install(&state.pool, &it, source)
        .await
        .map_err(AppError::Validation)?;
    tracing::info!(skill = %it.name, version = %it.version, "技能已安装");
    Ok(Json(json!({
        "ok": true,
        "name": it.name,
        "version": it.version,
        "sha256": it.sha256,
        "permissions": it.permissions,
        "permission_text": it.permissions.summary(),
    })))
}

#[derive(Debug, Deserialize)]
pub struct EnabledReq {
    pub enabled: bool,
}

/// POST /api/skills/{name}/enabled —— 启停只改状态，不动文件
pub async fn set_skill_enabled(
    State(state): State<crate::state::AppState>,
    AxumPath(name): AxumPath<String>,
    Json(req): Json<EnabledReq>,
) -> AppResult<Json<Value>> {
    let clean = sanitize_skill_name(&name);
    if clean.is_empty() || !skills_root().join(&clean).join("SKILL.md").is_file() {
        return Err(AppError::NotFound(format!("技能「{name}」不存在")));
    }
    crate::skills::market::set_enabled(&state.pool, &clean, req.enabled)
        .await
        .map_err(AppError::Validation)?;
    tracing::info!(skill = %clean, enabled = req.enabled, "技能启停");
    Ok(Json(json!({ "ok": true, "name": clean, "enabled": req.enabled })))
}
