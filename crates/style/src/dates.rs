//! 任务日期和用户本地日历之间的换算。
//!
//! 千枝把任务日期存成那一天的 UTC 零点，读的时候也按 UTC 取年月日，所以换了时区日期不变。
//! 别的软件可能存的是用户当地的零点（原版怎么存未经确认）。东八区的当地零点按 UTC 读是前一天，
//! 直接显示会早一天。

use time::{Date, Duration, Month, OffsetDateTime, UtcOffset};

const DAY_MS: i64 = 86_400_000;

/// 用户日历上的今天，写成 1970-01-01 起的天数，可以直接和任务日期比。
/// 不能拿当前时刻的 UTC 日子去比：西八区下午四点起 UTC 就到了第二天，
/// 东八区早上八点前 UTC 还是前一天。取不到时区时退回 UTC。
pub fn today() -> u64 {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    u64::try_from((now.date() - OffsetDateTime::UNIX_EPOCH.date()).whole_days()).unwrap_or(0)
}

/// 一段写明年月日的文字是 1970-01-01 起第几天。认 `2026-12-27`、`2026/12/27`、
/// `2026.12.27` 和 `2026年12月27日`，不存在的日子返回 `None`。
pub fn parse_day(text: &str) -> Option<i64> {
    let text = text.trim();
    let text = text.strip_suffix(['日', '号']).unwrap_or(text);
    let mut parts = text.split(['-', '/', '.', '年', '月']).map(str::trim);
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |s: &str| matches!(s.len(), 1 | 2) && s.bytes().all(|b| b.is_ascii_digit());
    let year = y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit());
    if parts.next().is_some() || !year || !digits(m) || !digits(d) {
        return None;
    }
    let month = Month::try_from(m.parse::<u8>().ok()?).ok()?;
    let date = Date::from_calendar_date(y.parse().ok()?, month, d.parse().ok()?).ok()?;
    Some((date - OffsetDateTime::UNIX_EPOCH.date()).whole_days())
}

/// 1970-01-01 起第几天，写成 `2026-12-27`。超出日历范围的写成空串。
pub fn day_text(day: i64) -> String {
    let day = Duration::days(day.clamp(-4_000_000, 4_000_000));
    let date = OffsetDateTime::UNIX_EPOCH.date().checked_add(day);
    date.map(|d| format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day()))
        .unwrap_or_default()
}

/// 任务时间戳是哪一天，1970-01-01 起的天数。
pub fn day_of(ms: i64) -> i64 {
    civil_ms(ms).div_euclid(DAY_MS)
}

/// 某个真实时刻在用户日历上是哪一天，1970-01-01 起的天数。
pub fn local_day(ms: i64) -> i64 {
    let Ok(at) = OffsetDateTime::from_unix_timestamp(ms.div_euclid(1000)) else {
        return 0;
    };
    let offset = UtcOffset::local_offset_at(at).unwrap_or(UtcOffset::UTC);
    (at.to_offset(offset).date() - OffsetDateTime::UNIX_EPOCH.date()).whole_days()
}

/// 任务时间戳换成「按 UTC 读就是正确日期」的毫秒数，只用来显示和画图，不写回文件。
pub fn civil_ms(ms: i64) -> i64 {
    if on_day_edge(ms) {
        return ms;
    }
    let offset = OffsetDateTime::from_unix_timestamp(ms.div_euclid(1000))
        .ok()
        .and_then(|at| UtcOffset::local_offset_at(at).ok())
        .map_or(0, |o| i64::from(o.whole_seconds()) * 1000);
    shift(ms, offset)
}

/// 正好落在当地一天的开头或最后一秒，才当成别的软件存的当地日期；
/// 其余时刻（例如按小时算出来的截止时间）仍按 UTC 读。
fn shift(ms: i64, offset: i64) -> i64 {
    if !on_day_edge(ms) && on_day_edge(ms + offset) {
        ms + offset
    } else {
        ms
    }
}

fn on_day_edge(ms: i64) -> bool {
    let rest = ms.rem_euclid(DAY_MS);
    rest == 0 || rest >= DAY_MS - 1000
}

#[cfg(test)]
mod tests {
    use super::{DAY_MS, day_text, parse_day, shift};

    const HOUR: i64 = 3_600_000;

    #[test]
    fn written_dates_round_trip_and_impossible_ones_are_refused() {
        for text in ["2026-12-27", "2026/12/27", "2026.12.27", "2026年12月27日"] {
            let day = parse_day(text).map(day_text);
            assert_eq!(day.as_deref(), Some("2026-12-27"), "{text}");
        }
        assert_eq!(
            parse_day("2028-2-29").map(day_text).as_deref(),
            Some("2028-02-29")
        );
        for text in ["2027-02-29", "26-12-27", "2026-12", "2026-12-27-1", "1.2.3"] {
            assert_eq!(parse_day(text), None, "{text}");
        }
    }

    #[test]
    fn local_day_edges_read_as_the_local_date_and_everything_else_stays() {
        let day = 20_822 * DAY_MS;
        for offset in [8 * HOUR, -8 * HOUR, 5 * HOUR + HOUR / 2] {
            assert_eq!(shift(day - offset, offset), day, "当地零点");
            let last = day + DAY_MS - 1;
            assert_eq!(shift(last - offset, offset), last, "当地最后一毫秒");
            // 千枝自己存的：UTC 零点、当天最后一毫秒、依赖顺延出来的零点后一毫秒。
            for own in [day, last, day + 1, day + 9 * HOUR] {
                assert_eq!(shift(own, offset), own);
            }
        }
    }
}
