//! 用量时间窗：把"今天 / 本周"翻译成 UTC 时刻。
//!
//! 为什么单独一个部门：账本（工作台）、房间预算（协作层）都要按**人的今天**切窗口，
//! 而库里存的是 UTC RFC3339。这条换算写两遍，迟早一边按本地切、一边按 UTC 切，
//! 于是同一个早晨两个数字对不上。
//!
//! 口径：本地日界（00:00）→ UTC。北京时间早上 8 点前不该被算成"昨天"。

use chrono::{DateTime, Datelike, Duration, Local, TimeZone, Utc};

/// N 天前的本地 00:00 → UTC（RFC3339）。`0` = 今天。
pub fn day_start_utc(days_back: i64) -> String {
    let today = Local::now().date_naive();
    let day = today - Duration::days(days_back);
    let naive = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    let dt: DateTime<Utc> = Local
        .from_local_datetime(&naive)
        .single()
        // 夏令时切换那一小时只存在于极少数时区；退到"现在"不改变量级，也比 panic 好
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(Utc::now);
    dt.to_rfc3339()
}

/// 本周一 00:00（本地）→ UTC
pub fn week_start_utc() -> String {
    let back = Local::now().date_naive().weekday().num_days_from_monday() as i64;
    day_start_utc(back)
}

#[cfg(test)]
mod usage_tests {
    use super::*;
    use chrono::DateTime;

    #[test]
    fn today_starts_at_local_midnight() {
        let cutoff = DateTime::parse_from_rfc3339(&day_start_utc(0)).expect("必须是合法 RFC3339");
        let local = cutoff.with_timezone(&Local);
        assert_eq!(local.time().format("%H:%M:%S").to_string(), "00:00:00");
    }

    #[test]
    fn week_start_is_a_monday_and_not_in_the_future() {
        let w = DateTime::parse_from_rfc3339(&week_start_utc()).unwrap().with_timezone(&Local);
        assert_eq!(w.format("%a").to_string(), "Mon");
        assert!(w <= Local::now(), "本周一不可能在未来");
    }

    #[test]
    fn earlier_days_monotonically_precede() {
        let d0 = DateTime::parse_from_rfc3339(&day_start_utc(0)).unwrap();
        let d3 = DateTime::parse_from_rfc3339(&day_start_utc(3)).unwrap();
        assert!(d3 < d0);
    }
}
