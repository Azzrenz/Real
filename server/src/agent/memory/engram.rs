//! 外挂静态知识表（Engram 式 n-gram 哈希查表 + 本地语义向量表）—— 把「记住」与「想」分开：
//! 本地经验库的固定规则 / 例行检查 / 指令卡常驻内存，查表零模型推理、零 Python 子进程；
//! 指令卡再叠一层**进程内语义**（bge-m3 向量表 5MB 常驻，HTTP 只取 query 向量），
//! 同义改写也能召回（n-gram 只管词面、语义管意思）。
//!
//! 数据源（只读，`D:\606\2026-12-17-23-02-05\data`）：
//! - `hard_rules.json`             固定规则（关键词确定性命中）
//! - `checklists.json`             例行检查（关键词命中）
//! - `exp_instructions.jsonl`      经验指令卡（1192 张）
//! - `exp_daw_instructions.jsonl`  三代 DAW 经验指令卡（34 张）
//! - `exp_code.jsonl`              代码符号索引（33034 条，文件:行号:符号）
//! 向量表：`D:\RealData\engram\cards_vec.bin`（由 `scripts/engram/embed_cards.py` 生成，1226×1024 f32）。
//!
//! 服务：bge-m3 在 `127.0.0.1:8082`（`D:\AI Model\vendor\start-embedding.bat` 启动，CPU 模式）。
//! `ensure_embedding()` 会在需要时探测并自动拉起它（幂等，不杀已有进程）。

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

/// 本地经验库数据目录（与 experience_bridge 的 EXP_HOME 同一处，只读）
const EXP_DATA_DIR: &str = r"D:\606\2026-12-17-23-02-05\data";
/// 指令卡向量表（embed_cards.py 生成；与 tables().cards 行序一一对应）
const CARDS_VEC_BIN: &str = r"D:\RealData\engram\cards_vec.bin";
/// 纠错数据离线蒸馏出的指令卡候选（scripts/engram/mine_corrections.py 生成；可人工审改删行）
const CORRECTION_CARDS: &str = r"D:\RealData\engram\corrections_cards.jsonl";
/// 工程经验卡（scripts/engram/seed_coding_experience.py 生成；多类别 categories）
const CODING_EXPERIENCE: &str = r"D:\RealData\engram\coding_experience.jsonl";
/// embedding 服务地址（env `REAL_EMBED_URL` 可覆盖）
const EMBED_URL_DEFAULT: &str = "http://127.0.0.1:8082";
/// embedding 服务启动器（幂等：已在监听就什么都不做；不杀进程）
const EMBED_START_BAT: &str = r"D:\AI Model\vendor\start-embedding.bat";
/// 每次注入的指令卡上限（与 Python 侧 MAX_ITEMS 一致）
pub const MAX_CARDS: usize = 3;

/// 命中可观测（进程内累计；重启归零）：lookup/recall 调用次数、命中次数、语义命中、单卡命中 top。
use std::sync::atomic::{AtomicU64, Ordering as AOrd};
static STAT_LOOKUPS: AtomicU64 = AtomicU64::new(0);
static STAT_HITS: AtomicU64 = AtomicU64::new(0);
static STAT_SEMANTIC_HITS: AtomicU64 = AtomicU64::new(0);
static CARD_HITS: OnceLock<std::sync::Mutex<HashMap<String, u64>>> = OnceLock::new();

fn note_card_hits(t: &Tables, idxs: &[usize]) {
    let m = CARD_HITS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    if let Ok(mut m) = m.lock() {
        for &i in idxs {
            if let Some(c) = t.cards.get(i) {
                let k = if c.card_id.trim().is_empty() {
                    c.title.chars().take(24).collect::<String>()
                } else {
                    c.card_id.clone()
                };
                if !k.is_empty() {
                    *m.entry(k).or_insert(0) += 1;
                }
            }
        }
    }
}

/// 命中可观测快照（健康面板用）：lookups / hits / hit_rate / semantic_hits / top_cards。
pub fn stats_json() -> serde_json::Value {
    let lookups = STAT_LOOKUPS.load(AOrd::Relaxed);
    let hits = STAT_HITS.load(AOrd::Relaxed);
    let mut top: Vec<(String, u64)> = CARD_HITS
        .get()
        .and_then(|m| m.lock().ok().map(|m| m.iter().map(|(k, v)| (k.clone(), *v)).collect()))
        .unwrap_or_default();
    top.sort_by(|a, b| b.1.cmp(&a.1));
    top.truncate(8);
    let hit_rate = if lookups == 0 { 0.0 } else { hits as f64 / lookups as f64 };
    serde_json::json!({
        "lookups": lookups,
        "hits": hits,
        "hit_rate": (hit_rate * 1000.0).round() / 1000.0,
        "semantic_hits": STAT_SEMANTIC_HITS.load(AOrd::Relaxed),
        "top_cards": top.iter().map(|(k, n)| serde_json::json!({"card": k, "hits": n})).collect::<Vec<_>>(),
    })
}
/// 单张指令卡渲染上限（与 Python 侧 MAX_CHARS 一致）
const CARD_MAX_CHARS: usize = 250;
/// 语义相似度准入（0.60：与经验库说明的「真实痛点 0.68-0.82、闲聊 0.45-0.47」实测门槛一致）
const SEM_MIN_SIM: f32 = 0.60;
/// 向量维度（bge-m3）
const EMBED_DIM: usize = 1024;

/// 查表开关（默认开；`REAL_EXP_ENGRAM=0` 或设置面板「本地辅助」关闭则回退纯 Python 路径）
pub fn enabled() -> bool {
    if !crate::config::settings::aux_local_on() {
        return false;
    }
    !matches!(
        std::env::var("REAL_EXP_ENGRAM").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

/// 设置面板「本地辅助（辅助模型）」状态快照：各表规模、语义向量、bge-m3 在线情况、开关。
pub async fn status_json() -> serde_json::Value {
    let t = tables();
    let code_rows = code_tables().rows.len();
    let vecs = card_vecs();
    let online = tokio::task::spawn_blocking(probe_embedding)
        .await
        .unwrap_or(false);
    let mut cats: Vec<(String, usize)> = t.cat_index.iter().map(|(k, v)| (k.clone(), v.len())).collect();
    cats.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let cat_total = cats.len();
    cats.truncate(16);
    let (fb_ok, fb_fail, fb_quarantined) = {
        let g = feedback_map().lock().ok();
        match g.as_deref() {
            Some(m) => {
                let mut o = 0i64;
                let mut f = 0i64;
                let mut q = 0i64;
                for (id, (ok, fail)) in m.iter() {
                    o += ok;
                    f += fail;
                    if !id.is_empty() && *fail >= 3 && *fail >= ok * 2 + 2 {
                        q += 1;
                    }
                }
                (o, f, q)
            }
            None => (0, 0, 0),
        }
    };
    serde_json::json!({
        "enabled": enabled(),
        "cards": t.cards.len(),
        "rules": t.rules.len(),
        "checklists": t.checklists.len(),
        "code_rows": code_rows,
        "semantic_loaded": vecs.is_some(),
        "semantic_cards": vecs.map(|v| v.count).unwrap_or(0),
        "semantic_dim": EMBED_DIM,
        "embed_online": online,
        "embed_url": embed_url(),
        "semantic_enabled": semantic_enabled(),
        "per_turn_semantic": per_turn_semantic(),
        "stats": stats_json(),
        "categories": cat_total,
        "top_categories": cats
            .iter()
            .map(|(k, n)| serde_json::json!({"name": k, "cards": n}))
            .collect::<Vec<_>>(),
        "feedback": { "ok": fb_ok, "fail": fb_fail, "quarantined": fb_quarantined },
    })
}

/// 语义兜底开关（默认开：`recall_experience` 本地未命中时回退 Python 语义召回；`REAL_EXP_SEMANTIC=0` 关）
pub fn semantic_enabled() -> bool {
    if !crate::config::settings::aux_semantic_on() {
        return false;
    }
    !matches!(
        std::env::var("REAL_EXP_SEMANTIC").ok().as_deref(),
        Some("0") | Some("off") | Some("false")
    )
}

/// 每轮自动注入是否允许回退 Python 语义（默认关：Python 起一次实测 ~13s，不适合每轮；`REAL_EXP_SEMANTIC_PER_TURN=1` 开）
pub fn per_turn_semantic() -> bool {
    matches!(
        std::env::var("REAL_EXP_SEMANTIC_PER_TURN").ok().as_deref(),
        Some("1") | Some("on") | Some("true")
    )
}

pub fn embed_url() -> String {
    std::env::var("REAL_EMBED_URL")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| EMBED_URL_DEFAULT.to_string())
}

#[derive(Debug, Clone, Deserialize)]
struct RawRule {
    #[serde(default)]
    rule: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    keywords: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawCategory {
    #[serde(default)]
    name: String,
    #[serde(default)]
    rules: Vec<RawRule>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct RawHardRules {
    #[serde(default)]
    categories: BTreeMap<String, RawCategory>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct RawChecklist {
    #[serde(default)]
    name: String,
    #[serde(default)]
    priority: String,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    items: Vec<String>,
    #[serde(default)]
    note: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct RawChecklists {
    #[serde(default)]
    checklists: Vec<RawChecklist>,
}

/// 一条指令卡（字段与 exp_instructions.jsonl 一一对应；运行时零生成，模板拼接）
#[derive(Debug, Clone, Deserialize, Default)]
pub struct Card {
    #[serde(default)]
    pub card_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub trigger: Vec<String>,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
    pub do_not: String,
    #[serde(default)]
    pub verify: String,
    #[serde(default)]
    pub scope: String,
    /// 多类别标签（同一经验可属多个类别，如 ["bat","windows","crlf"]）
    #[serde(default)]
    pub categories: Vec<String>,
}

#[derive(Debug, Clone)]
struct Rule {
    category: String,
    rule: String,
    detail: String,
    source: String,
    keywords: Vec<String>,
}

struct Tables {
    rules: Vec<Rule>,
    checklists: Vec<RawChecklist>,
    cards: Vec<Card>,
    /// 每张卡 trigger 的小写形态（ASCII 词按小写比、中文直接子串比）
    trig_lower: Vec<Vec<String>>,
    /// 字符 2-gram / ASCII 词哈希倒排：key = n-gram 哈希，值 = 卡片下标（Engram 式查表）
    postings: HashMap<u64, Vec<u16>>,
    /// 类别 → 卡片下标（多类别标签，小写归一；供按类别统计与检索加权）
    cat_index: HashMap<String, Vec<u16>>,
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// 文本 → 特征哈希集合：ASCII 词（≥2 字符）+ 字符 2-gram（跳过空白/标点）。
/// 这是查表的「键」生成器：同一函数给卡片建表、给查询生成键。
fn features(text: &str) -> Vec<u64> {
    let mut out: Vec<u64> = Vec::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let lower: Vec<char> = text.to_lowercase().chars().collect();
    let mut word = String::new();
    for &c in &lower {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            word.push(c);
        } else {
            if word.len() >= 2 {
                let h = fnv1a(format!("w:{word}").as_bytes());
                if seen.insert(h) {
                    out.push(h);
                }
            }
            word.clear();
        }
    }
    if word.len() >= 2 {
        let h = fnv1a(format!("w:{word}").as_bytes());
        if seen.insert(h) {
            out.push(h);
        }
    }
    let mut prev: Option<char> = None;
    for &c in &lower {
        if c.is_whitespace() || c.is_ascii_punctuation() {
            prev = None;
            continue;
        }
        if let Some(p) = prev {
            let mut g = String::with_capacity(8);
            g.push('b');
            g.push(':');
            g.push(p);
            g.push(c);
            let h = fnv1a(g.as_bytes());
            if seen.insert(h) {
                out.push(h);
            }
        }
        prev = Some(c);
    }
    out
}

fn read_jsonl_cards(file: &std::path::Path) -> Vec<Card> {
    let Ok(raw) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<Card>(l).ok())
        .collect()
}

fn card_index_text(c: &Card) -> String {
    let mut text = String::new();
    text.push_str(&c.trigger.join(" "));
    text.push(' ');
    text.push_str(&c.title);
    text.push(' ');
    text.push_str(&c.action);
    text.push(' ');
    text.push_str(&c.scope);
    text.push(' ');
    text.push_str(&c.categories.join(" "));
    text
}

fn load_tables() -> Tables {
    let dir = std::path::Path::new(EXP_DATA_DIR);
    let mut rules: Vec<Rule> = Vec::new();
    if let Ok(raw) = std::fs::read_to_string(dir.join("hard_rules.json")) {
        match serde_json::from_str::<RawHardRules>(&raw) {
            Ok(parsed) => {
                for (key, cat) in parsed.categories {
                    let cname = if cat.name.is_empty() { key } else { cat.name };
                    for r in cat.rules {
                        if r.rule.trim().is_empty() {
                            continue;
                        }
                        rules.push(Rule {
                            category: cname.clone(),
                            rule: r.rule,
                            detail: r.detail,
                            source: r.source,
                            keywords: r.keywords,
                        });
                    }
                }
            }
            Err(e) => tracing::warn!(error = %e, "engram：hard_rules.json 解析失败"),
        }
    }
    let mut checklists: Vec<RawChecklist> = Vec::new();
    if let Ok(raw) = std::fs::read_to_string(dir.join("checklists.json")) {
        match serde_json::from_str::<RawChecklists>(&raw) {
            Ok(parsed) => checklists = parsed.checklists,
            Err(e) => tracing::warn!(error = %e, "engram：checklists.json 解析失败"),
        }
    }
    let mut cards = read_jsonl_cards(&dir.join("exp_instructions.jsonl"));
    cards.extend(read_jsonl_cards(&dir.join("exp_daw_instructions.jsonl")));
    // 纠错数据 → 指令卡（离线蒸馏产物）：按 card_id 去重追加；仅走 n-gram（语义向量只覆盖前 N 张静态卡）
    let corr = read_jsonl_cards(std::path::Path::new(CORRECTION_CARDS));
    let corr_n = corr.len();
    let mut added_corr = 0usize;
    for c in corr {
        if c.card_id.trim().is_empty() || cards.iter().any(|x| x.card_id == c.card_id) {
            continue;
        }
        cards.push(c);
        added_corr += 1;
    }
    if corr_n > 0 {
        tracing::info!(added_corr, corr_n, "engram：纠错卡已并入静态知识表（n-gram 查表）");
    }
    // 工程经验卡（多类别）：与纠错卡同样按 card_id 去重追加
    let coding = read_jsonl_cards(std::path::Path::new(CODING_EXPERIENCE));
    let mut added_coding = 0usize;
    for c in coding {
        if c.card_id.trim().is_empty() || cards.iter().any(|x| x.card_id == c.card_id) {
            continue;
        }
        cards.push(c);
        added_coding += 1;
    }
    if added_coding > 0 {
        tracing::info!(added_coding, "engram：工程经验卡已并入静态知识表");
    }
    let mut cat_index: HashMap<String, Vec<u16>> = HashMap::new();
    for (i, c) in cards.iter().enumerate() {
        for cat in &c.categories {
            let k = cat.trim().to_lowercase();
            if !k.is_empty() {
                cat_index.entry(k).or_default().push(i as u16);
            }
        }
    }
    let mut trig_lower: Vec<Vec<String>> = Vec::with_capacity(cards.len());
    let mut postings: HashMap<u64, Vec<u16>> = HashMap::new();
    for (i, c) in cards.iter().enumerate() {
        trig_lower.push(c.trigger.iter().map(|t| t.trim().to_lowercase()).collect());
        for f in features(&card_index_text(c)) {
            postings.entry(f).or_default().push(i as u16);
        }
    }
    Tables {
        rules,
        checklists,
        cards,
        trig_lower,
        postings,
        cat_index,
    }
}

/// 经验数据文件签名（路径 + 大小 + 修改时间）：任一数据文件变动即视为新版本 → 热重载静态表，改 jsonl 无需重启。
fn data_signature() -> u64 {
    fn mix(h: &mut u64, s: &str, len: u64, mtime: u128) {
        for b in s.as_bytes() {
            *h ^= *b as u64;
            *h = h.wrapping_mul(0x100_0000_01b3);
        }
        *h ^= len;
        *h = h.wrapping_mul(0x100_0000_01b3);
        *h ^= (mtime as u64) ^ ((mtime >> 64) as u64).rotate_left(17);
        *h = h.wrapping_mul(0x100_0000_01b3);
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let dir = std::path::Path::new(EXP_DATA_DIR);
    let mut one = |path: &str| {
        let md = std::fs::metadata(path).ok();
        let len = md.as_ref().map(|m| m.len()).unwrap_or(0);
        let mt = md
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        mix(&mut h, path, len, mt);
    };
    for name in [
        "hard_rules.json",
        "checklists.json",
        "exp_instructions.jsonl",
        "exp_daw_instructions.jsonl",
    ] {
        let p = dir.join(name);
        one(&p.to_string_lossy());
    }
    one(CORRECTION_CARDS);
    one(CODING_EXPERIENCE);
    h
}

/// 静态知识表句柄（可热重载）：数据文件签名变化时重建整表，调用方拿 Arc 快照。
/// 经验（兼容 / 降级）：元数据读失败按 0 处理、签名仍确定，不影响加载。
fn tables() -> Arc<Tables> {
    static T: OnceLock<RwLock<(u64, Arc<Tables>)>> = OnceLock::new();
    let cell = T.get_or_init(|| RwLock::new((data_signature(), Arc::new(load_tables()))));
    let sig = data_signature();
    if let Ok(r) = cell.read() {
        if r.0 == sig {
            return r.1.clone();
        }
    }
    let mut w = cell.write().unwrap_or_else(|e| e.into_inner());
    if w.0 != sig {
        let fresh = Arc::new(load_tables());
        tracing::info!(cards = fresh.cards.len(), "engram：经验数据文件变化，静态表已热重载");
        *w = (sig, fresh);
    }
    w.1.clone()
}

/// 指令卡向量表（float32 LE，行序与 tables().cards 一致；缺失/损坏时返回 None，语义层退化为纯 n-gram）
struct CardVecs {
    count: usize,
    data: Vec<f32>,
}

fn card_vecs() -> Option<&'static CardVecs> {
    static V: OnceLock<Option<CardVecs>> = OnceLock::new();
    V.get_or_init(|| {
        let bytes = std::fs::read(CARDS_VEC_BIN).ok()?;
        if bytes.len() % 4 != 0 || bytes.is_empty() {
            return None;
        }
        let base = tables().cards.len();
        if base == 0 {
            return None;
        }
        let floats = bytes.len() / 4;
        if floats % EMBED_DIM != 0 {
            tracing::warn!(bytes = bytes.len(), "engram：cards_vec.bin 长度不是整行（重新跑 embed_cards.py）");
            return None;
        }
        let count = floats / EMBED_DIM;
        if count == 0 || count > base {
            tracing::warn!(
                rows = count,
                cards = base,
                "engram：cards_vec.bin 行数与指令卡不符（重新跑 scripts/engram/embed_cards.py）"
            );
            return None;
        }
        // 经验（兼容 / 降级）：向量表行数可少于卡数（新增静态卡未重算向量）——只覆盖前 N 张、其余走 n-gram；
        // 不能因为行数不等把整张向量表丢掉。
        // 经验（兼容 / 降级）：向量表行数可少于卡数（新增静态卡未重算向量）——只覆盖前 N 张、其余走 n-gram；
        // 不能因为行数不等把整张向量表丢掉。
        if count < base {
            tracing::debug!(rows = count, cards = base, "engram：语义向量覆盖前 N 张静态卡，其余卡走 n-gram");
        }
        let mut data = Vec::with_capacity(floats);
        for chunk in bytes.chunks_exact(4) {
            data.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
        Some(CardVecs { count, data })
    })
    .as_ref()
}

fn http_client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap_or_default()
    })
}

/// 取 query 的 bge-m3 向量（服务不在 / 超时 → None，静默降级）
async fn embed_query(text: &str) -> Option<Vec<f32>> {
    let url = format!("{}/v1/embeddings", embed_url());
    let body = serde_json::json!({ "model": "bge-m3", "input": [text] });
    let resp = http_client().post(&url).json(&body).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: serde_json::Value = resp.json().await.ok()?;
    let arr = v.get("data")?.get(0)?.get("embedding")?.as_array()?;
    if arr.len() != EMBED_DIM {
        return None;
    }
    let mut out: Vec<f32> = Vec::with_capacity(arr.len());
    for x in arr {
        out.push(x.as_f64()? as f32);
    }
    let norm = out.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm <= 0.0 {
        return None;
    }
    for x in out.iter_mut() {
        *x /= norm;
    }
    Some(out)
}

/// 指令卡语义查表：query 向量 × 1226 行矩阵点积（毫秒级）。返回 (cos, card_idx) 按 cos 降序。
async fn semantic_cards(query: &str) -> Vec<(f32, usize)> {
    let Some(cv) = card_vecs() else {
        return Vec::new();
    };
    // 服务不在时别干等 HTTP 超时（3s）：先 300ms TCP 探一下，不在直接退化纯 n-gram
    if !probe_embedding() {
        return Vec::new();
    }
    let Some(qv) = embed_query(query).await else {
        return Vec::new();
    };
    let mut scored: Vec<(f32, usize)> = Vec::with_capacity(cv.count);
    for i in 0..cv.count {
        let row = &cv.data[i * EMBED_DIM..(i + 1) * EMBED_DIM];
        let mut s = 0f32;
        for j in 0..EMBED_DIM {
            s += row[j] * qv[j];
        }
        scored.push((s, i));
    }
    scored.retain(|(s, _)| *s >= SEM_MIN_SIM);
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(6);
    if !scored.is_empty() {
        STAT_SEMANTIC_HITS.fetch_add(1, AOrd::Relaxed);
    }
    scored
}

/// 探测 embedding 服务端口（TCP，300ms 超时）。
pub fn probe_embedding() -> bool {
    let url = embed_url();
    let hostport = url
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .to_string();
    let addr: std::net::SocketAddr = match hostport.parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(300)).is_ok()
}

/// 确保 bge-m3 service 在线：已在监听立即返回；否则拉起 `start-embedding.bat` 并轮询等待（≤30s）。
/// 幂等：不杀已有进程；并发调用只起一次。任何失败只记 warn、返回 false。
pub async fn ensure_embedding() -> bool {
    if probe_embedding() {
        return true;
    }
    static STARTING: AtomicBool = AtomicBool::new(false);
    if STARTING.swap(true, Ordering::SeqCst) {
        // 另一处正在拉起：只轮询等待
        for _ in 0..100 {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            if probe_embedding() {
                return true;
            }
        }
        return false;
    }
    let launched = std::process::Command::new("cmd")
        .args(["/C", EMBED_START_BAT])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !launched {
        STARTING.store(false, Ordering::SeqCst);
        tracing::warn!("engram：bge-m3 启动器调用失败（{EMBED_START_BAT}）");
        return false;
    }
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        if probe_embedding() {
            tracing::info!("engram：bge-m3 embedding 服务已拉起（{}）", embed_url());
            STARTING.store(false, Ordering::SeqCst);
            return true;
        }
    }
    STARTING.store(false, Ordering::SeqCst);
    tracing::warn!("engram：等待 bge-m3 embedding 服务超时（30s）");
    false
}

/// 确定性固定规则匹配（与 exp_hardrules.match 同语义：命中任一关键词）。
fn match_rules(t: &Tables, query: &str, max_items: usize) -> Option<String> {
    let ql = query.to_lowercase();
    let hits: Vec<&Rule> = t
        .rules
        .iter()
        .filter(|r| {
            r.keywords.iter().any(|k| {
                let k = k.trim();
                if k.is_empty() {
                    return false;
                }
                if k.is_ascii() {
                    ql.contains(&k.to_lowercase())
                } else {
                    query.contains(k)
                }
            })
        })
        .collect();
    if hits.is_empty() {
        return None;
    }
    let mut out = vec![format!("[固定规则 {} 条]", hits.len().min(max_items))];
    for r in hits.iter().take(max_items) {
        out.push(format!("\n▸ [{}] {}", r.category, r.rule));
        if !r.detail.trim().is_empty() {
            out.push(format!("  {}", r.detail));
        }
        if !r.source.trim().is_empty() {
            out.push(format!("  出处：{}", r.source));
        }
    }
    Some(out.join("\n"))
}

/// 例行检查匹配（与 exp_checklist.run 同语义：context 命中 keywords 即提醒）。
fn match_checklists(t: &Tables, context: &str, max_items: usize) -> Option<String> {
    let mut hits: Vec<&RawChecklist> = t
        .checklists
        .iter()
        .filter(|cl| {
            cl.keywords.iter().any(|k| {
                !k.is_empty()
                    && if k.is_ascii() {
                        context.to_lowercase().contains(&k.to_lowercase())
                    } else {
                        context.contains(k.as_str())
                    }
            })
        })
        .collect();
    if hits.is_empty() {
        return None;
    }
    let prio = |p: &str| match p {
        "high" => 0,
        "medium" => 1,
        "low" => 2,
        _ => 1,
    };
    hits.sort_by_key(|c| prio(&c.priority));
    let mut out = vec!["[例行检查 after_task_part]".to_string()];
    for cl in hits.iter().take(max_items) {
        out.push(format!("\n▸ {}（{}）", cl.name, cl.priority));
        for it in &cl.items {
            out.push(format!("  - {it}"));
        }
        if !cl.note.trim().is_empty() {
            out.push(format!("  （{}）", cl.note));
        }
    }
    Some(out.join("\n"))
}

/// n-gram 查表打分 → top-k。得分 = trigger 短语命中×3 + 查询特征覆盖率×2 + 重叠数×0.01。
/// 准入：命中任一 trigger，或（重叠 ≥3 且覆盖率 ≥0.28）——防弱匹配噪声。
fn score_cards(t: &Tables, query: &str, k: usize) -> Vec<(f32, f32, usize)> {
    let qf = features(query);
    if qf.is_empty() {
        return Vec::new();
    }
    let ql = query.to_lowercase();
    let mut counts: HashMap<u16, u32> = HashMap::new();
    for f in &qf {
        if let Some(ids) = t.postings.get(f) {
            for &i in ids {
                *counts.entry(i).or_insert(0) += 1;
            }
        }
    }
    let qn = qf.len().max(1) as f32;
    let mut out: Vec<(f32, f32, usize)> = Vec::new();
    for (idx, _) in t.cards.iter().enumerate() {
        let ov = counts.get(&(idx as u16)).copied().unwrap_or(0);
        let ratio = ov as f32 / qn;
        let trig = t.trig_lower[idx]
            .iter()
            .filter(|tr| {
                !tr.is_empty()
                    && if tr.is_ascii() {
                        ql.contains(tr.as_str())
                    } else {
                        query.contains(tr.as_str())
                    }
            })
            .count();
        if trig == 0 && !(ov >= 3 && ratio >= 0.28) {
            continue;
        }
        let score = trig as f32 * 3.0 + ratio * 2.0 + ov as f32 * 0.01;
        out.push((score, ratio, idx));
    }
    out.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.2.cmp(&b.2))
    });
    out.truncate(k);
    out
}

/// 混合检索：n-gram 查表 ∪ 语义向量表（去重按 card_idx，打分取高者；再按 action 去重）。
/// 返回 (rank, sim, card_idx)，按 rank 降序、去重后截断 k。
async fn hybrid_cards(t: &Tables, query: &str, k: usize) -> Vec<(f32, f32, usize)> {
    let mut best: HashMap<usize, (f32, f32)> = HashMap::new(); // idx -> (rank, sim)
    for (score, ratio, idx) in score_cards(t, query, k * 2) {
        let e = best.entry(idx).or_insert((0.0, 0.0));
        if score > e.0 {
            *e = (score, ratio);
        }
    }
    let sem = semantic_cards(query).await;
    for (cos, idx) in sem {
        // 语义分折算到与 ngram score 可比的量纲（cos 0.55 → 0.5；0.9 → 4.0）
        let rank = ((cos - 0.50) * 10.0).max(0.0);
        let e = best.entry(idx).or_insert((0.0, 0.0));
        if rank > e.0 {
            *e = (rank, cos);
        }
    }
    // 结果归因加权：成功略加权、失败降权、反复失败权重 0（隔离不再进入注入池）
    let mut out: Vec<(f32, f32, usize)> = best
        .into_iter()
        .filter_map(|(i, (r, s))| {
            let w = feedback_weight(&t.cards[i].card_id);
            if w <= 0.0 {
                None
            } else {
                Some((r * w, s, i))
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.2.cmp(&b.2))
    });
    // 同 action 去重（不同 card_id 抽出的同一句话只留一条）
    let mut seen_action: HashSet<String> = HashSet::new();
    let mut dedup: Vec<(f32, f32, usize)> = Vec::new();
    for (r, s, i) in out {
        let act = t.cards[i].action.trim().to_string();
        if !act.is_empty() && !seen_action.insert(act) {
            continue;
        }
        dedup.push((r, s, i));
        if dedup.len() >= k {
            break;
        }
    }
    dedup
}

/// 单张指令卡 → 注入文本（模板拼接，零生成；与 Python format_instruction 同形）。
pub fn format_card(c: &Card) -> String {
    let mut lines = vec![format!("[经验提醒 #{}]", c.card_id)];
    if !c.action.trim().is_empty() {
        lines.push(format!("做什么：{}", c.action.trim()));
    }
    if !c.evidence.trim().is_empty() {
        lines.push(format!("依据：{}", c.evidence.trim()));
    }
    if !c.do_not.trim().is_empty() {
        lines.push(format!("不要做：{}", c.do_not.trim()));
    }
    if !c.verify.trim().is_empty() {
        lines.push(format!("验证：{}", c.verify.trim()));
    }
    if !c.scope.trim().is_empty() {
        lines.push(format!("适用：{}", c.scope.trim()));
    }
    if !c.categories.is_empty() {
        lines.push(format!("类别：{}", c.categories.join(" / ")));
    }
    if !c.title.trim().is_empty() {
        lines.push(format!("来源：{}", c.title.trim().chars().take(40).collect::<String>()));
    }
    let txt = lines.join("\n");
    if txt.chars().count() > CARD_MAX_CHARS {
        let mut t: String = txt.chars().take(CARD_MAX_CHARS).collect();
        t.push('…');
        t
    } else {
        txt
    }
}

/// 经验卡结果归因缓存：card_id → (ok, fail)；启动时从 `engram_feedback` 表载入，归因时同步更新。
static FEEDBACK: OnceLock<std::sync::Mutex<HashMap<String, (i64, i64)>>> = OnceLock::new();

fn feedback_map() -> &'static std::sync::Mutex<HashMap<String, (i64, i64)>> {
    FEEDBACK.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

/// 从库载入历史归因（进程启动调用一次；失败静默退化为无权重）。
pub async fn load_feedback(pool: &sqlx::SqlitePool) {
    let rows: Vec<(String, i64, i64)> = sqlx::query_as("SELECT card_id, ok, fail FROM engram_feedback")
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    if let Ok(mut m) = feedback_map().lock() {
        m.clear();
        for (id, ok, fail) in rows {
            if !id.is_empty() {
                m.insert(id, (ok, fail));
            }
        }
    }
}

/// 回合结果归因：本轮注入过的经验卡按成功/失败回写（内存缓存 + `engram_feedback` 表）。
pub async fn record_feedback(pool: &sqlx::SqlitePool, card_ids: &[String], ok: bool) {
    if card_ids.is_empty() {
        return;
    }
    if let Ok(mut m) = feedback_map().lock() {
        for id in card_ids {
            let e = m.entry(id.clone()).or_insert((0, 0));
            if ok {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
        }
    }
    let sql = if ok {
        "INSERT INTO engram_feedback (card_id, ok, fail, updated_at) VALUES (?1, 1, 0, datetime('now')) \
         ON CONFLICT(card_id) DO UPDATE SET ok = ok + 1, updated_at = datetime('now')"
    } else {
        "INSERT INTO engram_feedback (card_id, ok, fail, updated_at) VALUES (?1, 0, 1, datetime('now')) \
         ON CONFLICT(card_id) DO UPDATE SET fail = fail + 1, updated_at = datetime('now')"
    };
    for id in card_ids {
        if let Err(e) = sqlx::query(sql).bind(id).execute(pool).await {
            tracing::debug!(card = %id, error = %e, "engram：归因回写失败");
        }
    }
}

/// 归因权重：成功略加权、失败降权；失败 ≥3 且 ≥2×成功+2 → 0（隔离，不再注入）。
/// 经验（数值 / 边界）：权重 clamp 在 [0.3, 1.3]，避免少量反馈把分数拉爆或压死。
pub fn feedback_weight(card_id: &str) -> f32 {
    let (ok, fail) = feedback_map()
        .lock()
        .ok()
        .and_then(|m| m.get(card_id).copied())
        .unwrap_or((0, 0));
    if fail >= 3 && fail >= ok * 2 + 2 {
        return 0.0;
    }
    let w = 1.0 + 0.1 * ok.min(5) as f32 - 0.2 * fail.min(5) as f32;
    w.clamp(0.3, 1.3)
}

/// 每轮注入用：固定规则 + 例行检查 + 混合 top-k 指令卡（n-gram ∪ 语义；零子进程）。
/// 返回命中文本 + 命中的卡片 ID（供回合结束按结果归因加权/隔离）。
pub async fn lookup_with_cards(query: &str) -> Option<(String, Vec<String>)> {
    if !enabled() {
        return None;
    }
    let t = tables();
    let mut parts: Vec<String> = Vec::new();
    if let Some(r) = match_rules(&t, query, 6) {
        parts.push(r);
    }
    if let Some(cl) = match_checklists(&t, query, 4) {
        parts.push(cl);
    }
    let picked = hybrid_cards(&t, query, MAX_CARDS).await;
    STAT_LOOKUPS.fetch_add(1, AOrd::Relaxed);
    let mut ids: Vec<String> = Vec::new();
    if !picked.is_empty() {
        STAT_HITS.fetch_add(1, AOrd::Relaxed);
        let idxs: Vec<usize> = picked.iter().map(|(_, _, i)| *i).collect();
        note_card_hits(&t, &idxs);
        for i in &idxs {
            let id = t.cards[*i].card_id.trim();
            if !id.is_empty() {
                ids.push(id.to_string());
            }
        }
    }
    tracing::debug!(
        qlen = query.chars().count(),
        cards = picked.len(),
        top = picked.first().map(|(_, sim, _)| *sim).unwrap_or(0.0),
        "engram.lookup"
    );
    if !picked.is_empty() {
        parts.push(
            picked
                .iter()
                .map(|(_, _, i)| format_card(&t.cards[*i]))
                .collect::<Vec<_>>()
                .join("\n\n"),
        );
    }
    if parts.is_empty() {
        None
    } else {
        Some((parts.join("\n\n"), ids))
    }
}

/// 模型主动调 `recall_experience`（knowledge scope）用：混合 top-k 指令卡（含 sim/kind 行，与 Python 输出同形）。
pub async fn recall(query: &str, k: usize, kind: Option<&str>) -> Option<String> {
    if !enabled() {
        return None;
    }
    let t = tables();
    let k = k.clamp(1, MAX_CARDS);
    let kind_trim = kind.map(str::trim).filter(|s| !s.is_empty());
    let mut picked = hybrid_cards(&t, query, if kind_trim.is_some() { k * 3 } else { k }).await;
    if let Some(want) = kind_trim {
        picked.retain(|(_, _, i)| {
            let ck = t.cards[*i].kind.trim();
            let ck = if ck.is_empty() { "lesson" } else { ck };
            ck == want
        });
        picked.truncate(k);
    }
    STAT_LOOKUPS.fetch_add(1, AOrd::Relaxed);
    if picked.is_empty() {
        return None;
    }
    STAT_HITS.fetch_add(1, AOrd::Relaxed);
    {
        let idxs: Vec<usize> = picked.iter().map(|(_, _, i)| *i).collect();
        note_card_hits(&t, &idxs);
    }
    let items: Vec<String> = picked
        .iter()
        .map(|(_, sim, i)| {
            let c = &t.cards[*i];
            let kind = if c.kind.trim().is_empty() { "lesson" } else { c.kind.trim() };
            format!("{}\n  [sim={:.3} kind={}]", format_card(c), sim, kind)
        })
        .collect();
    Some(items.join("\n"))
}

// ── 代码符号本地查表（exp_code.jsonl，33034 条，文件:行号:符号）────────────────

#[derive(Debug, Clone, Deserialize)]
struct CodeRow {
    #[serde(default)]
    project: String,
    #[serde(default)]
    file: String,
    #[serde(default)]
    line: u32,
    #[serde(default)]
    symbol: String,
    #[serde(default)]
    signature: String,
    #[serde(default)]
    doc: String,
}

struct CodeTables {
    rows: Vec<CodeRow>,
    postings: HashMap<u64, Vec<u16>>,
}

fn load_code_tables() -> CodeTables {
    let path = std::path::Path::new(EXP_DATA_DIR).join("exp_code.jsonl");
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return CodeTables { rows: Vec::new(), postings: HashMap::new() };
    };
    let mut rows: Vec<CodeRow> = Vec::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(r) = serde_json::from_str::<CodeRow>(line) {
            if !r.symbol.trim().is_empty() || !r.file.trim().is_empty() {
                rows.push(r);
            }
        }
    }
    let mut postings: HashMap<u64, Vec<u16>> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        let mut text = String::new();
        text.push_str(&r.symbol);
        text.push(' ');
        text.push_str(&r.file);
        text.push(' ');
        text.push_str(&r.signature);
        text.push(' ');
        text.push_str(&r.doc);
        for f in features(&text) {
            postings.entry(f).or_default().push(i as u16);
        }
    }
    CodeTables { rows, postings }
}

fn code_tables() -> &'static CodeTables {
    static C: OnceLock<CodeTables> = OnceLock::new();
    C.get_or_init(load_code_tables)
}

/// 代码符号 n-gram 查表 → 与 exp_code_index.query 同形输出（`  [sim] project :: file:line  symbol`）。
pub fn code_lookup(query: &str, k: usize) -> Option<String> {
    if !enabled() {
        return None;
    }
    let ct = code_tables();
    if ct.rows.is_empty() {
        return None;
    }
    let qf = features(query);
    if qf.is_empty() {
        return None;
    }
    let ql = query.to_lowercase();
    let mut counts: HashMap<u16, u32> = HashMap::new();
    for f in &qf {
        if let Some(ids) = ct.postings.get(f) {
            for &i in ids {
                *counts.entry(i).or_insert(0) += 1;
            }
        }
    }
    let qn = qf.len().max(1) as f32;
    let k = k.clamp(1, 8);
    let mut scored: Vec<(f32, f32, usize)> = Vec::new();
    for (idx, r) in ct.rows.iter().enumerate() {
        let ov = counts.get(&(idx as u16)).copied().unwrap_or(0);
        let ratio = ov as f32 / qn;
        // 符号名直接出现在查询里（≥3 字符）→ 强命中（如问 "useChatScroll 在哪"）
        let sym = r.symbol.trim().to_lowercase();
        let exact = sym.len() >= 3 && ql.contains(&sym);
        if !exact && !(ov >= 2 && ratio >= 0.22) {
            continue;
        }
        let score = if exact { 4.0 } else { 0.0 } + ov as f32 * 0.5 + ratio * 2.0;
        scored.push((score, ratio, idx));
    }
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.2.cmp(&b.2))
    });
    if scored.is_empty() {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for (_, sim, idx) in scored.into_iter().take(k) {
        let r = &ct.rows[idx];
        out.push(format!(
            "  [{:.3}] {} :: {}:{}  {}",
            sim, r.project, r.file, r.line, r.symbol
        ));
        if !r.doc.trim().is_empty() {
            out.push(format!("         // {}", r.doc.trim().chars().take(100).collect::<String>()));
        }
    }
    Some(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_isolate_ascii_words_and_cjk_bigrams() {
        let f = features("播放指针 ASIO");
        assert!(!f.is_empty());
        assert_eq!(features("播放指针 ASIO"), features("播放指针 ASIO"));
    }

    #[test]
    fn card_format_matches_python_shape() {
        let c = Card {
            card_id: "x:1".into(),
            action: "先跑门禁".into(),
            do_not: "不要绕过".into(),
            verify: "gate 绿".into(),
            scope: "DAW".into(),
            ..Default::default()
        };
        let t = format_card(&c);
        assert!(t.starts_with("[经验提醒 #x:1]"));
        assert!(t.contains("做什么：先跑门禁"));
        assert!(t.contains("不要做：不要绕过"));
    }

    #[tokio::test]
    async fn lookup_hits_table_when_present() {
        if !std::path::Path::new(EXP_DATA_DIR).exists() {
            return;
        }
        let t = tables();
        assert!(!t.cards.is_empty(), "应加载到指令卡");
        assert!(!t.rules.is_empty(), "应加载到固定规则");
        let hit = lookup_with_cards("怎么查手册").await.expect("应命中指令卡").0;
        assert!(hit.contains("经验提醒"), "查手册应命中指令卡: {hit}");
    }

    #[tokio::test]
    async fn lookup_ignores_smalltalk() {
        if !std::path::Path::new(EXP_DATA_DIR).exists() {
            return;
        }
        assert!(lookup_with_cards("你好").await.is_none(), "闲聊不应命中");
    }

    #[test]
    fn code_lookup_finds_symbol_by_name() {
        if !std::path::Path::new(EXP_DATA_DIR).exists() {
            return;
        }
        let hit = code_lookup("useChatScroll 在哪", 3).expect("应命中代码符号");
        assert!(hit.contains("useChatScroll"), "应按符号名命中: {hit}");
    }

    #[test]
    fn category_index_covers_all_cards() {
        if !std::path::Path::new(EXP_DATA_DIR).exists() {
            return;
        }
        let t = tables();
        assert!(!t.cat_index.is_empty(), "应建出类别索引");
        for (cat, idxs) in &t.cat_index {
            assert!(!cat.is_empty());
            for &i in idxs {
                assert!((i as usize) < t.cards.len(), "类别 {cat} 下标越界");
                assert!(t.cards[i as usize].categories.iter().any(|c| c.trim().to_lowercase() == *cat));
            }
        }
        let ranked: Vec<usize> = t.cat_index.values().map(|v| v.len()).collect();
        assert!(ranked.iter().any(|&n| n >= 2), "应有跨多张卡的类别");
    }

    #[test]
    fn data_signature_is_deterministic() {
        let a = data_signature();
        let b = data_signature();
        assert_eq!(a, b, "同一状态下签名必须稳定，否则每轮误触发重载");
    }

    #[test]
    fn feedback_weight_rewards_success_and_quarantines_repeated_failure() {
        let _g = FB_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let ok_id = "exp-test-fb-ok-only";
        let bad_id = "exp-test-fb-fail-only";
        let mid_id = "exp-test-fb-neutral";
        {
            let mut m = feedback_map().lock().unwrap();
            m.insert(ok_id.into(), (4, 0));
            m.insert(bad_id.into(), (0, 4));
            m.insert(mid_id.into(), (1, 1));
        }
        assert!(feedback_weight(ok_id) > 1.0, "多次成功应加权");
        assert_eq!(feedback_weight(bad_id), 0.0, "反复失败应隔离");
        assert!(feedback_weight(mid_id) < 1.0 && feedback_weight(mid_id) > 0.0, "失败降权但不隔离");
        assert_eq!(feedback_weight("exp-test-fb-unknown"), 1.0, "无记录权重为 1");
        {
            let mut m = feedback_map().lock().unwrap();
            m.remove(ok_id);
            m.remove(bad_id);
            m.remove(mid_id);
        }
    }

    static FB_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[tokio::test]
    async fn feedback_persists_to_table_and_reloads() {
        let _g = FB_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        let ids = vec!["exp-test-fb-db".to_string()];
        record_feedback(&pool, &ids, true).await;
        record_feedback(&pool, &ids, false).await;
        let (ok, fail): (i64, i64) =
            sqlx::query_as("SELECT ok, fail FROM engram_feedback WHERE card_id = ?1")
                .bind("exp-test-fb-db")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((ok, fail), (1, 1), "成功/失败各回写一次");
        load_feedback(&pool).await;
        assert!(feedback_weight("exp-test-fb-db") < 1.0, "重新载入后权重生效");
        let _ = sqlx::query("DELETE FROM engram_feedback WHERE card_id = ?1")
            .bind("exp-test-fb-db")
            .execute(&pool)
            .await;
        load_feedback(&pool).await;
    }
}
