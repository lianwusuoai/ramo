//! 表格里日期和数字的认法。

use crate::table::Cell;

/// 普通写法的数字。`007`、手机号、身份证号这类当文字，免得丢掉前面的零或后面几位。
pub(crate) fn number(text: &str) -> Option<f64> {
    let t = text.trim();
    let digits = t.strip_prefix('-').unwrap_or(t);
    let plain = !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && digits.starts_with(|c: char| c.is_ascii_digit())
        && digits.ends_with(|c: char| c.is_ascii_digit());
    let id_like = digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.");
    let count = digits.bytes().filter(u8::is_ascii_digit).count();
    (plain && !id_like && count <= 10)
        .then(|| t.parse().ok())
        .flatten()
}

/// `月/日/年` 和 `日/月/年` 的先后。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    MonthFirst,
    DayFirst,
    /// 分不清，不猜。
    Unknown,
}

/// 从一整列判断：只要有一个数大于 12，就知道哪个是日。
pub(crate) fn date_order<'a>(values: impl Iterator<Item = &'a Cell>) -> Order {
    let mut found = Order::Unknown;
    for cell in values {
        let Cell::Text(t) = cell else { continue };
        let Some(([a, b, _], _)) = parts(t).filter(|(p, _)| p[0] <= 31) else {
            continue;
        };
        let here = match (a > 12, b > 12) {
            (true, false) => Order::DayFirst,
            (false, true) => Order::MonthFirst,
            _ => continue,
        };
        if found != Order::Unknown && found != here {
            return Order::Unknown;
        }
        found = here;
    }
    found
}

/// 三个数和后面的时间。
fn parts(text: &str) -> Option<([u32; 3], &str)> {
    let t = text.trim();
    let end = t
        .find(|c: char| c.is_whitespace() || c == 'T')
        .unwrap_or(t.len());
    let (day, time) = t.split_at(end);
    let mut found = [0u32; 3];
    let mut count = 0;
    for piece in day.split(['-', '/', '.', '年', '月', '日']) {
        if piece.is_empty() {
            continue;
        }
        let ok = piece.len() <= 4 && piece.bytes().all(|b| b.is_ascii_digit());
        *found.get_mut(count).filter(|_| ok)? = piece.parse().ok()?;
        count += 1;
    }
    (count == 3).then_some((found, time.trim_start_matches('T').trim()))
}

/// 认出来的日期写成 `2026-12-27`，带时间的加上 `14:30`。
pub(crate) fn date(text: &str, order: Order) -> Option<String> {
    let ([a, b, c], time) = parts(text)?;
    let (y, m, d) = match (a >= 1000, order) {
        (true, _) => (a, b, c),
        (false, Order::MonthFirst) if c >= 1000 => (c, a, b),
        (false, Order::DayFirst) if c >= 1000 => (c, b, a),
        _ => return None,
    };
    days(i64::from(y), m, d)?;
    let mut out = format!("{y:04}-{m:02}-{d:02}");
    if !time.is_empty() {
        let mut clock = time.split(':');
        let mut part = |max: u32| {
            let n: u32 = clock.next()?.parse().ok()?;
            (n <= max).then_some(n)
        };
        let (h, min) = (part(23)?, part(59)?);
        if (h, min) != (0, 0) {
            out.push_str(&format!(" {h:02}:{min:02}"));
        }
    }
    Some(out)
}

/// 文字里认出日期和数字。
pub(crate) fn typed(cell: &Cell, order: Order) -> Cell {
    let Cell::Text(text) = cell else {
        return cell.clone();
    };
    match date(text, order) {
        Some(date) => Cell::Date(date),
        None => number(text).map_or_else(|| cell.clone(), Cell::Number),
    }
}

/// `2026-12-27 14:30` → 毫秒，按 UTC 存，和软件里别处一致。1970 年以前的不要。
pub(crate) fn stamp(date: &str) -> Option<i64> {
    let (day, clock) = date.split_once(' ').unwrap_or((date, "00:00"));
    let mut parts = day.split('-');
    let mut next = || parts.next()?.parse::<u32>().ok();
    let day = days(i64::from(next()?), next()?, next()?)?;
    let (h, m) = clock.split_once(':')?;
    let minutes = h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?;
    let ms = day.checked_mul(86_400_000)? + minutes * 60_000;
    (ms >= 0).then_some(ms)
}

/// 1970-01-01 起第几天；没有这一天时为空。
pub(crate) fn days(year: i64, month: u32, day: u32) -> Option<i64> {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if day == 0 || day > last {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((i64::from(month) + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    Some(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468)
}

/// [`days`] 的反向。
pub(crate) fn from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, doy - (153 * mp + 2) / 5 + 1)
}
