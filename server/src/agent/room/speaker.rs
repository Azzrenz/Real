//! 发言权：**由后端算，不由模型决定**。
//!
//! 这是整层协作里最容易做错、也最值得做成纯函数的一处。交给模型会出现两种病：
//! 抢话（每个都想说，一条消息烧掉五倍钱）与冷场（互相客气，谁也不开口）。
//! 更现实的一条：让 N 个 Agent 各判断一次"该不该我说"，等于 N 次白烧的调用。
//!
//! 所以这里只做一件事：给一组标量，返回"下一个该谁"。纯函数，可穷举单测。

#[derive(Debug, Clone, PartialEq)]
pub struct Participant {
    pub id: String,
    pub name: String,
}

/// 为什么轮到它（写进 `room_turns.reason`，事后能复盘公平性）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// 用户/同伴点名
    Mention,
    /// 上一位交接给它
    Assigned,
    /// 纯轮转（跳过刚说过的那位）
    Rotation,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Mention => "mention",
            Reason::Assigned => "assigned",
            Reason::Rotation => "rotation",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Speaker {
    pub id: String,
    pub name: String,
    pub reason: Reason,
}

fn find<'a>(parts: &'a [Participant], id: &str) -> Option<&'a Participant> {
    parts.iter().find(|p| p.id == id)
}

/// 下一个发言者。`None` = 这条消息到此为止（预算用完 / 没人可发）。
///
/// 优先级是硬性的：点名的先来 → 交接的先来 → 剩下来回轮。
/// 预算一满就直接返回 `None`，**不留给"再补一句"的余地** —— 无闸门的房间会烧成漏斗。
pub fn next_speaker(
    parts: &[Participant],
    last: Option<&str>,
    mention: Option<&str>,
    assigned: Option<&str>,
    used: u32,
    budget: u32,
) -> Option<Speaker> {
    if parts.is_empty() || used >= budget {
        return None;
    }
    // 点名：允许点刚刚说过的那个人（用户明确要它继续说）
    if let Some(id) = mention {
        if let Some(p) = find(parts, id) {
            return Some(Speaker {
                id: p.id.clone(),
                name: p.name.clone(),
                reason: Reason::Mention,
            });
        }
    }
    // 交接：不允许原样丢回给刚说过的人（否则会自问自答死循环）
    if let Some(id) = assigned {
        if Some(id) != last {
            if let Some(p) = find(parts, id) {
                return Some(Speaker {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    reason: Reason::Assigned,
                });
            }
        }
    }
    // 轮转：名单顺序里的下一个；单人房间就是它自己
    let pick = parts.iter().find(|p| Some(p.id.as_str()) != last).or(parts.first())?;
    Some(Speaker {
        id: pick.id.clone(),
        name: pick.name.clone(),
        reason: Reason::Rotation,
    })
}

/// 从一段话里找"@某人"。只认名单里的名字，且要求 `@` 后**最长匹配** ——
/// 否则 `@阿罗2` 会错误命中 `阿罗`。
pub fn mention_in(text: &str, parts: &[Participant]) -> Option<String> {
    let mut best: Option<&Participant> = None;
    for p in parts {
        if p.name.trim().is_empty() {
            continue;
        }
        let needle = format!("@{}", p.name.trim());
        if text.contains(&needle) {
            // 同名字长度比较，取最长的那个（`@阿罗` 与 `@阿罗2` 同时存在时不能误配）
            if best.map(|b| p.name.len() > b.name.len()).unwrap_or(true) {
                best = Some(p);
            }
        }
    }
    best.map(|p| p.id.clone())
}

/// 预算：参与者数 × 系数。默认 2 —— 一人两次口，够"提一句 + 收一句"，
/// 又不会让五人群聊把一条消息打成一场会议。
pub fn budget_for(parts: usize) -> u32 {
    let factor = std::env::var("REAL_ROOM_FACTOR")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(2);
    (parts as u32).saturating_mul(factor).max(1)
}

#[cfg(test)]
mod speaker_tests {
    use super::*;

    fn room() -> Vec<Participant> {
        vec![
            Participant { id: "a".into(), name: "阿罗".into() },
            Participant { id: "b".into(), name: "贝斯".into() },
            Participant { id: "c".into(), name: "守门".into() },
        ]
    }

    #[test]
    fn mention_wins_over_everything() {
        let s = next_speaker(&room(), Some("a"), Some("c"), Some("b"), 0, 6).unwrap();
        assert_eq!(s.id, "c");
        assert_eq!(s.reason, Reason::Mention);
    }

    #[test]
    fn mention_may_target_the_last_speaker() {
        // 用户说"@阿罗 接着说"是合法指令，不能因为"刚说过"就忽略
        let s = next_speaker(&room(), Some("a"), Some("a"), None, 1, 6).unwrap();
        assert_eq!(s.id, "a");
        assert_eq!(s.reason, Reason::Mention);
    }

    #[test]
    fn assigned_skips_handoff_back_to_self() {
        // 交接给自己 = 自问自答，必须落到轮转
        let s = next_speaker(&room(), Some("b"), None, Some("b"), 1, 6).unwrap();
        assert_ne!(s.id, "b");
        assert_eq!(s.reason, Reason::Rotation);
    }

    #[test]
    fn rotation_skips_the_last_speaker() {
        let s = next_speaker(&room(), Some("a"), None, None, 1, 6).unwrap();
        assert_eq!(s.id, "b", "名单顺序里的下一个");
        let s2 = next_speaker(&room(), Some("c"), None, None, 2, 6).unwrap();
        assert_eq!(s2.id, "a", "到队尾要绕回队首");
    }

    #[test]
    fn budget_exhaustion_stops_the_room() {
        let s = next_speaker(&room(), Some("a"), Some("b"), None, 6, 6);
        assert!(s.is_none(), "预算到顶必须停，即使点了名");
        assert!(next_speaker(&room(), None, None, None, 99, 6).is_none());
    }

    #[test]
    fn empty_room_has_no_speaker() {
        assert!(next_speaker(&[], None, None, None, 0, 6).is_none());
    }

    #[test]
    fn single_participant_always_speaks_itself() {
        let one = vec![Participant { id: "a".into(), name: "阿罗".into() }];
        let s = next_speaker(&one, Some("a"), None, None, 1, 2).unwrap();
        assert_eq!(s.id, "a", "只有一个人时，轮转就是它自己");
        assert!(next_speaker(&one, Some("a"), None, None, 2, 2).is_none());
    }

    #[test]
    fn mention_only_matches_names_on_the_roster() {
        let m = mention_in("这个交给 @贝斯 吧", &room()).unwrap();
        assert_eq!(m, "b");
        assert_eq!(mention_in("没有点名的句子", &room()), None);
        assert_eq!(mention_in("@路人甲 说的", &room()), None, "名单外的人不算");
    }

    #[test]
    fn longest_name_wins_when_prefixes_collide() {
        let parts = vec![
            Participant { id: "a".into(), name: "阿罗".into() },
            Participant { id: "b".into(), name: "阿罗二".into() },
        ];
        assert_eq!(mention_in("@阿罗二 你来", &parts).unwrap(), "b");
        assert_eq!(mention_in("@阿罗 你来", &parts).unwrap(), "a");
    }

    #[test]
    fn budget_scales_with_headcount() {
        assert_eq!(budget_for(3), 6);
        assert_eq!(budget_for(1), 2);
        assert_eq!(budget_for(0), 1, "空房间也要留一次，不能除零式地变成 0");
    }
}
