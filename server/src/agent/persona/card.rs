//! Agent 卡：一个 Agent 的**可执行人格**。
//!
//! 真相源是 `<data>/agents/<id>/AGENT.md`，不是数据库。DB 只存索引与开关。
//! 卡被手改后，读侧以文件为准（并回写 `card_hash`），DB 不冒充真相。
//!
//! 结构（frontmatter 之后必须有一个 `<!-- #card -->` 标记，其后才是给模型看的人格正文）：
//!
//! ```markdown
//! ---
//! name: 阿罗
//! role: 管资料整理与归档
//! avatar: 📚
//! model:
//! skills: [文件归档, 去重]
//! ---
//!
//! <!-- #card -->
//! 你叫阿罗。你只管一件事：把一堆乱文件变成能找得到的结构。
//! ```
//!
//! **为什么限 800 字：** 卡块在每个请求的最前段，且是前缀里唯一的变量段。
//! 它越长，换 Agent 时 miss 的 token 越多（见 ADR 0001）。超限报错而不是静默截断 ——
//! 截断会把「边界条款」切掉，模型于是越界干活，而人以为已经写清楚了。

/// 卡正文上限（字符数，按 chars 计——中文一字一算，不按字节）
pub const CARD_MAX_CHARS: usize = 800;
/// 人格正文的起止标记（frontmatter 之后必须出现）
pub const CARD_MARKER: &str = "<!-- #card -->";

#[derive(Debug, Clone, PartialEq)]
pub enum CardError {
    /// 缺 `<!-- #card -->`：没有正文的卡等于没有卡
    MissingMarker,
    /// 标记之后是空的
    EmptyBody,
    /// 超过上限
    TooLong(usize),
    /// frontmatter 里没有 name
    MissingName,
}

impl std::fmt::Display for CardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CardError::MissingMarker => write!(
                f,
                "卡缺少 `{CARD_MARKER}` 标记：frontmatter 之后必须跟这个标记，其后才是人格正文"
            ),
            CardError::EmptyBody => write!(
                f,
                "`{CARD_MARKER}` 之后没有正文：写一两句「你是谁、你只管什么、什么时候该拒绝」"
            ),
            CardError::TooLong(n) => write!(
                f,
                "卡正文 {n} 字，超过上限 {CARD_MAX_CHARS} 字：卡在每条请求的最前段，越长越贵。删到只剩边界与口吻"
            ),
            CardError::MissingName => write!(f, "frontmatter 缺 `name`：Agent 必须有名字"),
        }
    }
}

impl std::error::Error for CardError {}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PersonaCard {
    pub name: String,
    pub role: String,
    pub avatar: String,
    /// 空 = 跟随全局设置
    pub model: String,
    /// 只影响按需注入的技能索引，不影响固定前缀与工具面
    pub skills: Vec<String>,
    /// `<!-- #card -->` 之后的正文（已 trim）
    pub body: String,
}

/// 解析一张卡。**任何不合格都返回错误，不降级**——降级会让人以为卡生效了。
pub fn parse(raw: &str) -> Result<PersonaCard, CardError> {
    let (front, rest) = split_frontmatter(raw);
    let mut card = PersonaCard::default();
    for line in front.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "name" => card.name = v.to_string(),
            "role" => card.role = v.to_string(),
            "avatar" => card.avatar = v.to_string(),
            "model" => card.model = v.to_string(),
            "skills" => card.skills = parse_list(v),
            _ => {}
        }
    }
    if card.name.trim().is_empty() {
        return Err(CardError::MissingName);
    }
    let idx = rest.find(CARD_MARKER).ok_or(CardError::MissingMarker)?;
    let body = strip_html_comments(rest[idx + CARD_MARKER.len()..].trim());
    if body.trim().is_empty() {
        return Err(CardError::EmptyBody);
    }
    let n = body.chars().count();
    if n > CARD_MAX_CHARS {
        return Err(CardError::TooLong(n));
    }
    card.body = body;
    Ok(card)
}

/// 切成 (frontmatter 正文, frontmatter 之后的全文)。没有 frontmatter 时前半为空。
fn split_frontmatter(raw: &str) -> (&str, &str) {
    let t = raw.trim_start();
    let Some(rest) = t.strip_prefix("---") else {
        return ("", t);
    };
    // 首个分隔行之后才是内容；要找**成对**的 `---`
    let after_first = &rest[rest.find('\n').map(|i| i + 1).unwrap_or(rest.len())..];
    match after_first.find("\n---") {
        Some(i) => (
            &after_first[..i],
            // 越过闭合的 `---` 及其所在行
            after_first[i..]
                .find('\n')
                .map(|j| &after_first[i + j + 1..])
                .unwrap_or(""),
        ),
        None => ("", t),
    }
}

/// `[a, b]` / `a, b` / `a` 三种写法都收
fn parse_list(v: &str) -> Vec<String> {
    v.trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 剥掉 HTML 注释（注记是给人看的，绝不能进提示词）
fn strip_html_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("<!--") {
        out.push_str(&rest[..i]);
        match rest[i..].find("-->") {
            Some(j) => rest = &rest[i + j + 3..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// fnv1a（32 位）：判「文件被手改过」用的轻量摘要，不做安全用途。
pub fn hash(raw: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in raw.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// 渲染成可直接拼进前缀的文本：名字 + 职责点名 + 正文。
///
/// 名字与职责**必须在正文之前**：模型对「你是谁」的第一印象来自这一行，
/// 只给正文会让它把自己当默认人格。
pub fn render(card: &PersonaCard) -> String {
    let mut out = String::new();
    out.push_str(&format!("【你的身份】{}\n", card.name.trim()));
    if !card.role.trim().is_empty() {
        out.push_str(&format!("【职责】{}\n", card.role.trim()));
    }
    out.push('\n');
    out.push_str(&card.body);
    out
}

#[cfg(test)]
mod card_tests {
    use super::*;

    const OK: &str = r#"---
name: 阿罗
role: 管资料整理与归档
avatar: 📚
skills: [文件归档, 去重]
---

<!-- 这是给人看的注记，不该进提示词 -->
<!-- #card -->
你叫阿罗。你只管一件事：把乱文件变成能找得到的结构。
要改代码、跑测试的活，明确说「这不是我的活」。
"#;

    #[test]
    fn parses_frontmatter_and_body() {
        let c = parse(OK).expect("合格卡必须解析成功");
        assert_eq!(c.name, "阿罗");
        assert_eq!(c.role, "管资料整理与归档");
        assert_eq!(c.avatar, "📚");
        assert_eq!(c.skills, vec!["文件归档".to_string(), "去重".to_string()]);
        assert!(c.body.starts_with("你叫阿罗"));
        assert!(!c.body.contains("注记"), "标记之前的注释不该混进正文");
    }

    #[test]
    fn render_puts_name_and_role_before_body() {
        let c = parse(OK).unwrap();
        let r = render(&c);
        assert!(r.starts_with("【你的身份】阿罗"), "身份行必须最前：{r}");
        assert!(r.contains("【职责】管资料整理与归档"));
        assert!(r.find("【职责】").unwrap() < r.find("你叫阿罗").unwrap());
    }

    #[test]
    fn missing_marker_is_an_error_not_an_empty_card() {
        let raw = "---\nname: X\n---\n\n没有标记的正文";
        assert_eq!(parse(raw), Err(CardError::MissingMarker));
    }

    #[test]
    fn empty_body_is_an_error() {
        let raw = "---\nname: X\n---\n\n<!-- #card -->\n\n";
        assert_eq!(parse(raw), Err(CardError::EmptyBody));
    }

    #[test]
    fn too_long_is_an_error_and_says_the_limit() {
        let long = "字".repeat(CARD_MAX_CHARS + 1);
        let raw = format!("---\nname: X\n---\n\n<!-- #card -->\n{long}");
        match parse(&raw) {
            Err(CardError::TooLong(n)) => assert_eq!(n, CARD_MAX_CHARS + 1),
            other => panic!("超长必须报错，实际：{other:?}"),
        }
        // 错误文案必须给出上限与出路，不能只说"太长"
        let msg = CardError::TooLong(CARD_MAX_CHARS + 1).to_string();
        assert!(msg.contains(&CARD_MAX_CHARS.to_string()));
        assert!(msg.contains("删到只剩边界与口吻"));
    }

    #[test]
    fn missing_name_is_an_error() {
        let raw = "---\nrole: 无名\n---\n\n<!-- #card -->\n正文";
        assert_eq!(parse(raw), Err(CardError::MissingName));
    }

    #[test]
    fn exactly_at_limit_passes() {
        let body = "字".repeat(CARD_MAX_CHARS);
        let raw = format!("---\nname: X\n---\n\n<!-- #card -->\n{body}");
        assert!(parse(&raw).is_ok(), "恰好 800 字应当通过（边界是 ≤）");
    }

    #[test]
    fn hash_changes_when_card_changes() {
        let a = hash(OK);
        assert_eq!(a, hash(OK), "同内容摘要必须稳定");
        assert_ne!(a, hash(&format!("{OK}\n多一句")));
    }

    #[test]
    fn skills_accept_three_spellings() {
        assert_eq!(parse_list("[a, b]"), vec!["a", "b"]);
        assert_eq!(parse_list("a,b"), vec!["a", "b"]);
        assert_eq!(parse_list("a"), vec!["a"]);
        assert!(parse_list("[]").is_empty());
    }
}
