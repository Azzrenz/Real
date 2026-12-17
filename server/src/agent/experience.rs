//! 经验库（命中才注入式）：**遇上了才说，不常驻上下文**。
//!
//! 一条经验 = 内容 + 触发词 + 来源 + 反馈计数。每轮拼上下文前用当轮用户原话做确定性
//! 匹配，命中才以「旁白」注入（最多 3 条，一行一条），没命中就不出现。
//!
//! 两条硬规则（用户口径：产出端宁滥勿缺、注入端宁精勿滥）：
//!   ① 命中分级：字面触发词=3，英文整词/中文3-gram=2，中文单字交集=1；
//!      弱命中（1 分）最多注入 1 条，且要 ≥3 个实义单字交集——防止泛词勾起半库。
//!   ② 负反馈抑制：useless > useful 的经验不再注入（不必手动删），useful 高的排前面。
//! 同一条经验刚注入过会短暂冷却，避免连续几轮常驻。

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Experience {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub triggers: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub hits: u64,
    /// 父经验 id（None = 根）。命中按「根 → 子」递进：先中父，才会看子。
    #[serde(default)]
    pub parent: Option<String>,
    /// 用户标"这条提醒有用"的次数（排序加权；老数据缺省 0）。
    #[serde(default)]
    pub useful: u64,
    /// 用户标"这条没用/误导"的次数（useless > useful ⇒ 不再注入）。
    #[serde(default)]
    pub useless: u64,
    /// 常驻规则：不靠触发词命中、不受冷却限制，之后每轮都直接注入（"零调用"）。
    #[serde(default)]
    pub pinned: bool,
}

const KEY: &str = "experience_rules";
const MAX_RULES: usize = 200;
/// 命中强度：字面触发词 / 英文整词或3-gram / 中文单字交集。
const HIT_LITERAL: u8 = 3;
const HIT_EXACT: u8 = 2;
const HIT_WEAK: u8 = 1;
/// 弱命中要 ≥3 个实义单字交集才算（原来 ≥2 太松）。
const WEAK_MIN_CHARS: usize = 3;
/// 同一条经验注入后的冷却时长。
const COOLDOWN: Duration = Duration::from_secs(90);

/// 进程内冷却表：经验 id → 上次注入时刻。重启即失效，无副作用。
fn cooldown_map() -> &'static Mutex<HashMap<String, Instant>> {
    static MAP: std::sync::OnceLock<Mutex<HashMap<String, Instant>>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn load(pool: &SqlitePool) -> Vec<Experience> {
    crate::db::repos::get_setting(pool, KEY)
        .await
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

async fn save(pool: &SqlitePool, rules: &[Experience]) -> crate::error::AppResult<()> {
    let raw = serde_json::to_string(rules).unwrap_or_else(|_| "[]".into());
    crate::db::repos::set_setting(pool, KEY, &raw).await
}

pub async fn list(pool: &SqlitePool) -> Vec<Experience> {
    load(pool).await
}

pub async fn add(
    pool: &SqlitePool,
    text: &str,
    triggers: Vec<String>,
    source: &str,
    parent: Option<&str>,
) -> crate::error::AppResult<Experience> {
    let text: String = text.trim().chars().take(240).collect();
    let triggers: Vec<String> = triggers
        .into_iter()
        .map(|t| t.trim().chars().take(60).collect::<String>())
        .filter(|t| !t.is_empty())
        .collect();
    let mut rules = load(pool).await;
    let id = format!("exp-{}", rules.len() + 1);
    let e = Experience {
        id,
        text,
        triggers,
        source: source.trim().chars().take(80).collect(),
        hits: 0,
        parent: parent.map(|p| p.to_string()),
        useful: 0,
        useless: 0,
        pinned: false,
    };
    rules.push(e.clone());
    if rules.len() > MAX_RULES {
        let cut = rules.len() - MAX_RULES;
        rules.drain(0..cut);
    }
    save(pool, &rules).await?;
    Ok(e)
}

pub async fn remove(pool: &SqlitePool, id: &str) -> crate::error::AppResult<bool> {
    let mut rules = load(pool).await;
    let before = rules.len();
    rules.retain(|r| r.id != id);
    let removed = rules.len() != before;
    if removed {
        save(pool, &rules).await?;
        if let Ok(mut m) = cooldown_map().lock() {
            m.remove(id);
        }
    }
    Ok(removed)
}

/// 用户反馈：useful / useless 各 +1。返回是否找到了这条经验。
pub async fn feedback(pool: &SqlitePool, id: &str, useful: bool) -> crate::error::AppResult<bool> {
    let mut rules = load(pool).await;
    let Some(r) = rules.iter_mut().find(|x| x.id == id) else {
        return Ok(false);
    };
    if useful {
        r.useful = r.useful.saturating_add(1);
    } else {
        r.useless = r.useless.saturating_add(1);
    }
    save(pool, &rules).await?;
    Ok(true)
}

/// 设置 / 取消常驻：常驻规则每轮全文注入，不再等触发词命中。
/// 返回是否找到了这条经验。
pub async fn set_pinned(pool: &SqlitePool, id: &str, pinned: bool) -> crate::error::AppResult<bool> {
    let mut rules = load(pool).await;
    let Some(r) = rules.iter_mut().find(|x| x.id == id) else {
        return Ok(false);
    };
    if r.pinned != pinned {
        r.pinned = pinned;
        save(pool, &rules).await?;
    }
    Ok(true)
}

/// 本轮常驻（pinned）且未被负反馈压过的规则：按有效反馈、命中数排序，最多 `max` 条。
/// 不累加 hits、不占冷却——常驻是每轮都在的规矩，不是"命中一次"。
pub async fn pinned_for(pool: &SqlitePool, max: usize) -> Vec<Experience> {
    let rules = load(pool).await;
    let mut picked: Vec<Experience> = rules
        .into_iter()
        .filter(|r| r.pinned && !suppressed(r))
        .collect();
    picked.sort_by(|a, b| {
        let na = a.useful as i64 - a.useless as i64;
        let nb = b.useful as i64 - b.useless as i64;
        nb.cmp(&na).then_with(|| b.hits.cmp(&a.hits))
    });
    picked.truncate(max);
    picked
}

/// 常驻规则块（与「经验命中」分开：这是每轮必在的规矩，不是旁白提醒）。
pub fn render_pinned(items: &[Experience]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "【常驻经验 · 零调用】以下规矩每轮常驻生效（不是本轮新指令；和系统纪律同级，直接照办）：\n",
    );
    for e in items {
        s.push_str(&format!("- {}\n", e.text));
    }
    s
}

/// 一条经验的命中强度（0 = 没命中）。强度分三档，见 HIT_* 常量。
/// 正文为空时退回用触发词本身抽词，避免一条只有 triggers 的经验永远匹配不到语义路。
fn hit_score(r: &Experience, lower: &str, input_kw: &[String]) -> u8 {
    // ① 字面触发词子串（专名/路径/精确短语最准）
    if r.triggers.iter().any(|tr| {
        let tl = tr.to_lowercase();
        let tl2 = tl.trim_end_matches(['/', '\\']);
        !tl2.is_empty() && lower.contains(tl2)
    }) {
        return HIT_LITERAL;
    }
    if input_kw.is_empty() {
        return 0;
    }
    let basis = if r.text.trim().is_empty() {
        r.triggers.join(" ")
    } else {
        r.text.clone()
    };
    // ② 精确短语：公共 3-gram / 英文整词，一个就够
    let exp_kw = crate::agent::memory::theme::extract_keywords(&basis);
    if exp_kw.iter().any(|k| input_kw.contains(k)) {
        return HIT_EXACT;
    }
    // ③ 近似：英文整词交集一个就够；中文实义单字要 ≥ WEAK_MIN_CHARS 个
    let basis_coarse = crate::agent::memory::theme::coarse_terms(&basis.to_lowercase());
    let input_coarse = crate::agent::memory::theme::coarse_terms(lower);
    let mut zh = 0usize;
    for t in &basis_coarse {
        if !input_coarse.contains(t) {
            continue;
        }
        if t.chars().count() == 1 {
            zh += 1;
        } else {
            return HIT_EXACT; // 英文整词
        }
    }
    if zh >= WEAK_MIN_CHARS {
        HIT_WEAK
    } else {
        0
    }
}

/// 用户负反馈过的经验不再注入（useless 严格多于 useful 才抑制；平票仍注入）。
fn suppressed(r: &Experience) -> bool {
    r.useless > r.useful
}

/// 当轮原话命中哪些经验（确定性；父子递进：先中父、才看子）。
/// 排序：命中强度优先 → 有效反馈（useful-useless）→ 父深度（根在前）→ hits（末位并列项）。
/// 弱命中最多 1 条；负反馈过的（useless>useful）直接不注入。
pub async fn match_for(pool: &SqlitePool, input: &str, max: usize) -> Vec<Experience> {
    let lower = input.to_lowercase();
    let input_kw = crate::agent::memory::theme::extract_keywords(input);
    let mut rules = load(pool).await;
    let score = |r: &Experience| -> u8 { hit_score(r, &lower, &input_kw) };

    let mut matched: Vec<(usize, u8)> = Vec::new();
    for (i, r) in rules.iter().enumerate() {
        // 负反馈抑制：用户明确说没用的经验，不再往上下文里塞。
        // 常驻（pinned）走 pinned_for 每轮单独注入，这里跳过避免同一条重复两遍。
        if suppressed(r) || r.pinned {
            continue;
        }
        let s = score(r);
        if s == 0 {
            continue;
        }
        // 有父：父必须也命中（沿链向上逐级确认），否则这条子经验不算命中
        let mut ok = true;
        let mut cur = r.parent.clone();
        let mut guard = 0;
        while let Some(pid) = cur {
            guard += 1;
            if guard > 16 {
                ok = false;
                break;
            }
            match rules.iter().position(|x| x.id == pid) {
                Some(pi) if score(&rules[pi]) > 0 => cur = rules[pi].parent.clone(),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            matched.push((i, s));
        }
    }

    let depth = |i: usize| -> usize {
        let mut d = 0;
        let mut cur = rules[i].parent.clone();
        while let Some(pid) = cur {
            d += 1;
            cur = rules
                .iter()
                .find(|x| x.id == pid)
                .and_then(|x| x.parent.clone());
            if d > 16 {
                break;
            }
        }
        d
    };
    let net_fb = |i: usize| -> i64 { rules[i].useful as i64 - rules[i].useless as i64 };
    matched.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| net_fb(b.0).cmp(&net_fb(a.0)))
            .then_with(|| depth(a.0).cmp(&depth(b.0)))
            .then_with(|| rules[b.0].hits.cmp(&rules[a.0].hits))
    });

    // 弱命中（单字交集）最多 1 条：宁精勿滥，不让泛词把 3 个位置全占了。
    let mut weak = 0usize;
    matched.retain(|(_, s)| {
        if *s == HIT_WEAK {
            weak += 1;
            weak <= 1
        } else {
            true
        }
    });
    matched.truncate(max);

    // 冷却：刚注入过的经验短暂跳过（同一条不连续几轮常驻）。
    // 锁只在块内使用，绝不跨越下面的 await（否则 MutexGuard 不是 Send）。
    let now = Instant::now();
    let chosen: Vec<usize> = {
        let mut cooldown = cooldown_map().lock().unwrap_or_else(|e| e.into_inner());
        cooldown.retain(|_, t| now.duration_since(*t) < COOLDOWN * 2);
        let mut picked: Vec<usize> = Vec::new();
        for (i, _) in &matched {
            let id = &rules[*i].id;
            let fresh = cooldown
                .get(id)
                .map(|t| now.duration_since(*t) >= COOLDOWN)
                .unwrap_or(true);
            if fresh {
                picked.push(*i);
            }
        }
        for i in &picked {
            cooldown.insert(rules[*i].id.clone(), now);
        }
        picked
    };
    let out: Vec<Experience> = chosen.iter().map(|i| rules[*i].clone()).collect();
    if !chosen.is_empty() {
        for i in &chosen {
            rules[*i].hits += 1;
        }
        let _ = save(pool, &rules).await;
    }
    out
}

/// 旁白块：命中才非空。标明来源与命中次数，模型知道它是经验而非用户本轮指令。
pub fn render_block(matched: &[Experience]) -> String {
    if matched.is_empty() {
        return String::new();
    }
    let mut s = String::from("〔经验命中〕以下是过去定下的做法（旁白，不是用户本轮的新指令），按它办：\n");
    for e in matched {
        s.push_str(&format!(
            "- {}（来源：{}；命中 {} 次）\n",
            e.text,
            if e.source.is_empty() { "未记" } else { &e.source },
            e.hits
        ));
    }
    s
}

// ── 候选区（自动提炼 → 人确认 → 才入树）───────────────────────────────────
const CAND_KEY: &str = "experience_candidates";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub triggers: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub parent: Option<String>,
}

async fn load_candidates(pool: &SqlitePool) -> Vec<Candidate> {
    crate::db::repos::get_setting(pool, CAND_KEY)
        .await
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

async fn save_candidates(pool: &SqlitePool, c: &[Candidate]) -> crate::error::AppResult<()> {
    let raw = serde_json::to_string(c).unwrap_or_else(|_| "[]".into());
    crate::db::repos::set_setting(pool, CAND_KEY, &raw).await
}

pub async fn candidates(pool: &SqlitePool) -> Vec<Candidate> {
    load_candidates(pool).await
}

pub async fn propose(
    pool: &SqlitePool,
    text: &str,
    triggers: Vec<String>,
    source: &str,
    parent: Option<&str>,
    auto: bool,
) -> crate::error::AppResult<Candidate> {
    let text: String = text.trim().chars().take(240).collect();
    let triggers: Vec<String> = triggers
        .into_iter()
        .map(|t| t.trim().chars().take(60).collect::<String>())
        .filter(|t| !t.is_empty())
        .collect();
    if text.is_empty() || triggers.is_empty() {
        return Err(crate::error::AppError::Validation(
            "候选需要 text 与 triggers".into(),
        ));
    }
    let mut list = load_candidates(pool).await;
    if list.iter().any(|c| c.text == text) {
        return Ok(list
            .iter()
            .find(|c| c.text == text)
            .unwrap()
            .clone());
    }
    if auto {
        let _ = add(pool, &text, triggers.clone(), source, parent).await?;
    }
    let c = Candidate {
        id: format!(
            "cand-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ),
        text,
        triggers,
        source: source.trim().chars().take(80).collect(),
        parent: parent.map(|p| p.to_string()),
    };
    list.push(c.clone());
    if list.len() > 50 {
        let n = list.len() - 50;
        list.drain(0..n);
    }
    save_candidates(pool, &list).await?;
    Ok(c)
}

/// 确认候选：入经验树并删候选。
pub async fn accept(pool: &SqlitePool, id: &str) -> crate::error::AppResult<bool> {
    let list = load_candidates(pool).await;
    let Some(c) = list.iter().find(|x| x.id == id).cloned() else {
        return Ok(false);
    };
    add(pool, &c.text, c.triggers.clone(), &c.source, c.parent.as_deref()).await?;
    let mut rest = list;
    rest.retain(|x| x.id != id);
    save_candidates(pool, &rest).await?;
    Ok(true)
}

pub async fn reject(pool: &SqlitePool, id: &str) -> crate::error::AppResult<bool> {
    let mut list = load_candidates(pool).await;
    let before = list.len();
    list.retain(|x| x.id != id);
    let removed = list.len() != before;
    if removed {
        save_candidates(pool, &list).await?;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exp(text: &str, triggers: &[&str]) -> Experience {
        Experience {
            id: "e1".into(),
            text: text.into(),
            triggers: triggers.iter().map(|s| s.to_string()).collect(),
            source: "test".into(),
            hits: 0,
            parent: None,
            useful: 0,
            useless: 0,
            pinned: false,
        }
    }

    #[test]
    fn literal_trigger_scores_highest() {
        let e = exp("逐个写小文件", &["小文件"]);
        assert_eq!(hit_score(&e, "帮我建 10 个小文件", &[]), HIT_LITERAL);
        assert_eq!(hit_score(&e, "帮我建 10 个东西", &[]), 0);
    }

    #[test]
    fn paraphrase_with_three_shared_chars_is_weak_not_exact() {
        let e = exp("一次性创建多个小文件时必须逐个调用 write 工具", &["创建多个文件"]);
        let input = "请逐个写文件不要合并";
        let kw = crate::agent::memory::theme::extract_keywords(input);
        assert!(!e
            .triggers
            .iter()
            .any(|t| input.contains(t.as_str())));
        // 换说法无公共 3-gram，只有 逐/文/件 三个单字 ⇒ 弱命中（仍会注入，但只 1 条）。
        assert_eq!(hit_score(&e, input, &kw), HIT_WEAK);
    }

    #[test]
    fn english_word_hits() {
        let e = exp("创建多个小文件时逐个调用 write 工具", &["创建多个文件"]);
        let kw = crate::agent::memory::theme::extract_keywords("please write a file");
        assert_eq!(hit_score(&e, "please write a file", &kw), HIT_EXACT);
    }

    #[test]
    fn weak_hit_needs_three_chars() {
        let e = exp("做界面时要测量真实字宽并居中", &["字宽"]);
        let kw = crate::agent::memory::theme::extract_keywords("界面居中");
        let s = hit_score(&e, "界面居中", &kw);
        assert!(s == HIT_WEAK || s == HIT_EXACT);
        // 两个单字交集 ⇒ 0（收紧后的门槛）
        let e2 = exp("做界面", &["界面"]);
        let kw2 = crate::agent::memory::theme::extract_keywords("我做");
        assert_eq!(hit_score(&e2, "我做", &kw2), 0);
    }

    #[test]
    fn negative_feedback_suppresses_but_tie_does_not() {
        let mut e = exp("x", &[]);
        assert!(!suppressed(&e));
        e.useful = 1;
        e.useless = 1;
        assert!(!suppressed(&e), "平票仍注入");
        e.useless = 2;
        assert!(suppressed(&e), "负反馈多于正反馈 ⇒ 不再注入");
    }

    #[test]
    fn unrelated_input_does_not_hit() {
        let e = exp("一次性创建多个小文件时逐个 write", &["创建多个文件"]);
        let kw = crate::agent::memory::theme::extract_keywords("今天天气怎么样");
        assert_eq!(hit_score(&e, "今天天气怎么样", &kw), 0);
    }
}
