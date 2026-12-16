//! Agent 身份层接口（0021）。
//!
//! 契约：**卡是真相源**。改名、换职责、换口吻都改卡（`PUT .../card`），
//! 本层负责「解析 → 落盘 → 回写索引」三步，任何一步失败都不留半成品。
//! `enabled` 是唯一不写在卡里的开关（它是运行时状态，不是人格）。

use crate::agent::persona::{self, card};
use crate::db::repos;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

/// 列表：按「启用 → 最近用过 → 建得早」排，与任务列表的排序口径一致。
pub async fn list(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let rows = repos::list_agents(&state.pool).await?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            // 索引里记的 hash 与文件不一致 = 卡被手改过。如实报出来，界面提示"以文件为准"。
            let stale = persona::read_raw(&r.id)
                .map(|raw| card::hash(&raw) != r.card_hash)
                .unwrap_or(false);
            json!({
                "id": r.id, "name": r.name, "role": r.role, "avatar": r.avatar,
                "model": r.model, "enabled": r.enabled != 0,
                "card_stale": stale,
                "last_active_at": r.last_active_at,
                "created_at": r.created_at,
            })
        })
        .collect();
    Ok(Json(json!({"agents": items})))
}

#[derive(Debug, Deserialize)]
pub struct CreateAgentReq {
    /// 缺省从 name 派生（中文名派生不出合法 id 时要求显式给）
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub avatar: String,
    /// 卡的正文（`<!-- #card -->` 之后那段）；缺省给一段起始模板
    #[serde(default)]
    pub body: String,
}

pub async fn create(
    State(state): State<AppState>,
    Json(req): Json<CreateAgentReq>,
) -> AppResult<Json<Value>> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err(AppError::Validation("name 不能为空".into()));
    }
    let id = {
        let given = persona::sanitize_id(&req.id);
        if given.is_empty() {
            // 中文名消毒后为空：不猜拼音，直接要求给 id（猜错的 id 比报错更难查）
            persona::sanitize_id(name)
        } else {
            given
        }
    };
    if id.is_empty() {
        return Err(AppError::Validation(
            "id 必须是 ascii 字母/数字/连字符：中文名请显式提供 id（例如 `aluo`）".into(),
        ));
    }
    if repos::get_agent(&state.pool, &id).await?.is_some() {
        return Err(AppError::Validation(format!("Agent `{id}` 已存在")));
    }
    let body = if req.body.trim().is_empty() {
        format!(
            "你是{name}。{}\n<!-- 写清三件事：你只管什么、什么时候该拒绝、说话什么口吻。正文上限 {} 字。 -->",
            if req.role.trim().is_empty() { "把分到手里的活干完，干不完就说干不完。" } else { req.role.trim() },
            card::CARD_MAX_CHARS
        )
    } else {
        req.body.clone()
    };
    let raw = render_card(&req.avatar, name, req.role.trim(), &body);
    // 先写卡（卡是真相源），入库失败时把文件删掉，不留孤儿
    let parsed = persona::save(&id, &raw).map_err(AppError::Validation)?;
    if let Err(e) = repos::upsert_agent(
        &state.pool,
        &id,
        &parsed.name,
        &parsed.role,
        &parsed.avatar,
        &parsed.model,
        &card::hash(&raw),
    )
    .await
    {
        if let Some(dir) = persona::agent_dir(&id) {
            let _ = std::fs::remove_dir_all(dir);
        }
        return Err(e);
    }
    tracing::info!(agent = %id, "Agent 已创建");
    Ok(Json(json!({"agent": {"id": id, "name": parsed.name, "role": parsed.role}})))
}

/// 读卡原文（编辑器用）。解析失败也把原文给出来 —— 人得先看见自己写错了哪。
pub async fn get_card(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    if repos::get_agent(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("Agent {id} 不存在")));
    }
    let raw = persona::read_raw(&id)
        .ok_or_else(|| AppError::NotFound(format!("Agent {id} 的卡文件不存在")))?;
    let (parsed, error) = match card::parse(&raw) {
        Ok(c) => (Some(json!({"name": c.name, "role": c.role, "avatar": c.avatar, "model": c.model, "skills": c.skills})), Value::Null),
        Err(e) => (None, json!(e.to_string())),
    };
    Ok(Json(json!({"raw": raw, "card": parsed, "error": error})))
}

#[derive(Debug, Deserialize)]
pub struct PutCardReq {
    pub raw: String,
}

pub async fn put_card(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PutCardReq>,
) -> AppResult<Json<Value>> {
    if repos::get_agent(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("Agent {id} 不存在")));
    }
    // 先把旧卡存进修订史，再覆盖 —— 改坏了还能照着上一版改回去。
    // 保留历史失败不该挡住改卡（用户当下的意图优先），但要留痕。
    if let Err(e) = persona::snapshot(&id) {
        tracing::warn!(agent = %id, error = %e, "旧卡存档失败（修订史缺这一笔）");
    }
    let parsed = persona::save(&id, &req.raw).map_err(AppError::Validation)?;
    repos::upsert_agent(
        &state.pool,
        &id,
        &parsed.name,
        &parsed.role,
        &parsed.avatar,
        &parsed.model,
        &card::hash(&req.raw),
    )
    .await?;
    tracing::info!(agent = %id, name = %parsed.name, "Agent 卡已更新");
    Ok(Json(json!({"ok": true, "card": {"name": parsed.name, "role": parsed.role}})))
}

/// GET /api/agents/{id}/history —— 修订史列表（新的在前）
pub async fn history(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    if repos::get_agent(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("Agent {id} 不存在")));
    }
    Ok(Json(json!({ "versions": persona::list_history(&id) })))
}

/// GET /api/agents/{id}/history/{stamp} —— 某一版卡原文
pub async fn history_item(
    State(state): State<AppState>,
    Path((id, stamp)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    if repos::get_agent(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("Agent {id} 不存在")));
    }
    let raw = persona::read_history(&id, &stamp)
        .ok_or_else(|| AppError::NotFound(format!("修订版本 {stamp} 不存在")))?;
    Ok(Json(json!({ "stamp": stamp, "raw": raw })))
}

#[derive(Debug, Deserialize)]
pub struct ToggleReq {
    pub enabled: bool,
}

pub async fn toggle(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ToggleReq>,
) -> AppResult<Json<Value>> {
    if repos::get_agent(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("Agent {id} 不存在")));
    }
    repos::set_agent_enabled(&state.pool, &id, req.enabled).await?;
    Ok(Json(json!({"ok": true, "enabled": req.enabled})))
}

/// 删 Agent：库与目录一起清。会话不删（任务不该因为删了个身份就消失），只解除绑定。
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    if repos::get_agent(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("Agent {id} 不存在")));
    }
    repos::delete_agent(&state.pool, &id).await?;
    // 只删自己那一层目录（id 已消毒，不含分隔符）
    if let Some(dir) = persona::agent_dir(&id) {
        if dir.starts_with(crate::path::data_root::agents_dir()) && dir.exists() {
            if let Err(e) = std::fs::remove_dir_all(&dir) {
                tracing::warn!(agent = %id, error = %e, "Agent 目录删除失败（索引已删，文件残留）");
            }
        }
    }
    tracing::info!(agent = %id, "Agent 已删除");
    Ok(Json(json!({"ok": true})))
}

// ── 学你：语料与口径（P4.5）──
//
// 两条路都只做一件事：把**你的话**放进卡。
// 差别在通道：`voice` 是你已经挑好的原话；`distill` 是让模型从一段聊天里挑，
// 挑出来的规矩不直接写卡，而是落成「待点头」候选——口径比语料重，必须人签字。

#[derive(Debug, Deserialize)]
pub struct VoiceReq {
    /// 原话样例（一句一条，不要改写）
    pub samples: Vec<String>,
}

/// POST /api/agents/{id}/voice —— 追加语料到卡的「## 我说话的样子」
pub async fn append_voice(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<VoiceReq>,
) -> AppResult<Json<Value>> {
    if repos::get_agent(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("Agent {id} 不存在")));
    }
    let old = persona::read_raw(&id)
        .ok_or_else(|| AppError::NotFound(format!("Agent {id} 的卡文件不存在")))?;
    let (new_raw, added, skipped) =
        persona::append_voice_to_raw(&old, &req.samples).map_err(AppError::Validation)?;
    if added == 0 {
        return Ok(Json(json!({
            "ok": true, "added": 0, "skipped": skipped, "unchanged": true,
        })));
    }
    if let Err(e) = persona::snapshot(&id) {
        tracing::warn!(agent = %id, error = %e, "写语料前存档失败（修订史缺这一笔）");
    }
    let parsed = persona::save(&id, &new_raw).map_err(AppError::Validation)?;
    repos::upsert_agent(
        &state.pool,
        &id,
        &parsed.name,
        &parsed.role,
        &parsed.avatar,
        &parsed.model,
        &card::hash(&new_raw),
    )
    .await?;
    tracing::info!(agent = %id, added, skipped, "语料已写入卡");
    Ok(Json(json!({
        "ok": true, "added": added, "skipped": skipped,
    })))
}

#[derive(Debug, Deserialize)]
pub struct DistillReq {
    /// 一段聊天记录（你自己说的话越多越好）
    pub text: String,
    /// false = 只提炼给你看；true = 语料写卡、规矩进待点头
    #[serde(default)]
    pub save: bool,
}

const DISTILL_SYSTEM: &str = r#"你从一段聊天记录里提炼**这个人自己**说话的样子与做事的规矩。

只输出 JSON（不要代码块、不要解释）：
{"voice":["原话1","原话2"],"rules":[{"name":"…","summary":"…","evidence":"…"}]}

规则：
- voice 只收**这个人自己说的原话**，3–6 条，每条 ≤40 字，一个字都不要改写、不要润色、不要合并。
  挑那些一听就知道是他：口头习惯、断句、爱用的词、给结论的方式。
- rules 只收他**明确表达过**的判断标准（要什么、不要什么、什么算做完），0–3 条。
  name ≤16 字；summary 一句话；evidence 必须引用他的原话片段。**没说过的不许编**。
- 数量宁少勿多。凑数的语料会把人格带偏。"#;

/// POST /api/agents/{id}/distill —— 从一段聊天里提炼"你的语料 + 你的规矩"
pub async fn distill(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DistillReq>,
) -> AppResult<Json<Value>> {
    if repos::get_agent(&state.pool, &id).await?.is_none() {
        return Err(AppError::NotFound(format!("Agent {id} 不存在")));
    }
    let text = req.text.trim();
    if text.chars().count() < 80 {
        return Err(AppError::Validation(
            "贴进来的内容太少：至少 80 字，且最好包含你自己说的话".into(),
        ));
    }
    // 只取尾部：提炼看的是"怎么说"，不是把整段聊天塞进请求
    let feed: String = {
        let chars: Vec<char> = text.chars().collect();
        let start = chars.len().saturating_sub(6000);
        chars[start..].iter().collect()
    };
    let model = state.cfg.llm_model.clone();
    let req_llm = crate::model::types::ResponsesRequest::builder(&model)
        .instructions(DISTILL_SYSTEM.to_string())
        .input(vec![crate::model::types::InputItem::user_message(&feed)])
        .temperature(0.2)
        .max_output_tokens(900)
        .user("distill")
        .build();
    let res = state
        .llm
        .stream_complete(&req_llm)
        .await
        .map_err(|e| AppError::Internal(format!("提炼失败：{e}")))?;
    let (voice, rules) = parse_distill(&res.output_text);
    if voice.is_empty() && rules.is_empty() {
        return Ok(Json(json!({
            "voice": [], "rules": [], "saved": false,
            "note": "这段里没提炼出可用的语料或规矩（不强凑）",
        })));
    }
    if !req.save {
        return Ok(Json(json!({ "voice": voice, "rules": rules, "saved": false })));
    }

    // 语料直接写卡（它只是"怎么说"，不改变边界）
    let mut added = 0usize;
    let mut skipped = 0usize;
    if !voice.is_empty() {
        let old = persona::read_raw(&id)
            .ok_or_else(|| AppError::NotFound(format!("Agent {id} 的卡文件不存在")))?;
        let (new_raw, a, s) =
            persona::append_voice_to_raw(&old, &voice).map_err(AppError::Validation)?;
        added = a;
        skipped = s;
        if a > 0 {
            if let Err(e) = persona::snapshot(&id) {
                tracing::warn!(agent = %id, error = %e, "写语料前存档失败");
            }
            let parsed = persona::save(&id, &new_raw).map_err(AppError::Validation)?;
            repos::upsert_agent(
                &state.pool,
                &id,
                &parsed.name,
                &parsed.role,
                &parsed.avatar,
                &parsed.model,
                &card::hash(&new_raw),
            )
            .await?;
        }
    }
    // 规矩不直接写卡：落成待点头候选（人点头才生效）
    let items: Vec<Value> = rules
        .iter()
        .map(|r| {
            json!({
                "type": "rule",
                "name": r.get("name").cloned().unwrap_or(Value::Null),
                "summary": r.get("summary").cloned().unwrap_or(Value::Null),
                "evidence": r.get("evidence").cloned().unwrap_or(Value::Null),
                "category": "口径",
            })
        })
        .collect();
    let persisted = crate::agent::evolution::persist_candidates(&state.pool, "", &id, items).await;
    tracing::info!(agent = %id, voice_added = added, rules = persisted.len(), "已从聊天记录学你");
    Ok(Json(json!({
        "voice": voice, "rules": rules, "saved": true,
        "voice_added": added, "voice_skipped": skipped,
        "pending_rules": persisted,
    })))
}

/// 从模型输出里抠出（语料, 规矩）。宁缺毋滥：没名字/没证据的规矩直接丢。
fn parse_distill(raw: &str) -> (Vec<String>, Vec<Value>) {
    let t = raw.trim();
    let (Some(s), Some(e)) = (t.find('{'), t.rfind('}')) else {
        return (Vec::new(), Vec::new());
    };
    if e <= s {
        return (Vec::new(), Vec::new());
    }
    let Ok(obj) = serde_json::from_str::<Value>(&t[s..=e]) else {
        return (Vec::new(), Vec::new());
    };
    let voice: Vec<String> = obj
        .get("voice")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty() && x.chars().count() <= 120)
                .collect()
        })
        .unwrap_or_default();
    let rules: Vec<Value> = obj
        .get("rules")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|r| {
                    ["name", "summary", "evidence"].iter().all(|k| {
                        r.get(*k)
                            .and_then(|v| v.as_str())
                            .map(|x| !x.trim().is_empty())
                            .unwrap_or(false)
                    })
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    (voice, rules)
}

/// 卡的起始模板：**空正文也能用**，但不能没有正文（解析器会拒空卡）。
fn render_card(avatar: &str, name: &str, role: &str, body: &str) -> String {
    format!(
        "---\nname: {name}\nrole: {role}\navatar: {}\nmodel: \nskills: []\n---\n\n<!-- #card -->\n{}\n",
        if avatar.trim().is_empty() { "◇" } else { avatar.trim() },
        body.trim()
    )
}

#[cfg(test)]
mod agent_route_tests {
    use super::render_card;
    use crate::agent::persona::card;

    #[test]
    fn generated_card_parses() {
        let raw = render_card("📚", "阿罗", "管归档", "你只管归档。");
        let c = card::parse(&raw).expect("模板必须自己能解析");
        assert_eq!(c.name, "阿罗");
        assert_eq!(c.role, "管归档");
        assert_eq!(c.avatar, "📚");
        assert_eq!(c.body, "你只管归档。");
    }

    #[test]
    fn empty_avatar_falls_back_to_diamond() {
        let raw = render_card("", "X", "", "正文");
        assert!(raw.contains("avatar: ◇"));
    }
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod agents_tests;
