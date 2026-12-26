//! 任务日期和用户本地日历之间的换算。
//!
//! 千枝把任务日期存成那一天的 UTC 零点，读的时候也按 UTC 取年月日，所以换了时区日期不变。
//! 别的软件可能存的是用户当地的零点（原版怎么存未经确认）。东八区的当地零点按 UTC 读是前一天，
//! 直接显示会早一天。

use time::{OffsetDateTime, UtcOffset};

const DAY_MS: i64 = 86_400_000;

/// 用户日历上的今天，写成 1970-01-01 起的天数，可以直接和任务日期比。
/// 不能拿当前时刻的 UTC 日子去比：西八区下午四点起 UTC 就到了第二天，
/// 东八区早上八点前 UTC 还是前一天。取不到时区时退回 UTC。
pub fn today() -> u64 {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    u64::try_from((now.date() - OffsetDateTime::UNIX_EPOCH.date()).whole_days()).unwrap_or(0)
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
    use super::{DAY_MS, shift};

    const HOUR: i64 = 3_600_000;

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
