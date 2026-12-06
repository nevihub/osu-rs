//! The date, set and integer keywords of the search syntax (`lastplayed`, `ranked`, `created`, `played`, `divisor`, `status`).
//!
//! lazer: osu.Game/Screens/Select/FilterQueryParser.cs FilterQueryParser.tryUpdateDateAgoRange, tryUpdateRankedDateRange,
//! TryUpdateCriteriaSet, tryUpdateCriteriaRange<T>, tryParseEnum, tryParseBool
//!
//! A `DateTimeOffset` is held as milliseconds since 1970-01-01 UTC (`i64`).
//! shortcut: `DateTimeOffset.Now` is taken as UTC, so `AddMonths` / `AddYears` clamp the day of month in UTC instead of the local clock; upgrade
//! if a month-end boundary in the user's time zone matters.

use super::criteria::{Operator, OptionalRange};
use super::data::OnlineStatus;
use std::collections::BTreeSet;

/// `DateTimeOffset.MinValue` (0001-01-01T00:00:00Z)
pub const DATE_MIN: i64 = -62_135_596_800_000;
/// `DateTimeOffset.MaxValue` (9999-12-31T23:59:59.9999999Z), at millisecond resolution
pub const DATE_MAX: i64 = 253_402_300_799_999;

const MS_PER_DAY: i64 = 86_400_000;

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

fn in_range(ms: i64) -> Option<i64> {
    (DATE_MIN..=DATE_MAX).contains(&ms).then_some(ms)
}

/// `new DateTimeOffset(year, month, day, 0, 0, 0, TimeSpan.Zero)`: `None` where it throws `ArgumentOutOfRangeException`.
pub fn date_only(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day) * MS_PER_DAY)
}

/// `DateTimeOffset.AddMonths` (the day of month is clamped to the target month's length)
pub fn add_months(ms: i64, months: i64) -> Option<i64> {
    let days = ms.div_euclid(MS_PER_DAY);
    let rem = ms.rem_euclid(MS_PER_DAY);
    let (y, m, d) = civil_from_days(days);
    let total = y * 12 + (m - 1) + months;
    let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    if !(1..=9999).contains(&ny) {
        return None;
    }
    let nd = d.min(days_in_month(ny, nm));
    in_range(days_from_civil(ny, nm, nd) * MS_PER_DAY + rem)
}

pub fn add_years(ms: i64, years: i64) -> Option<i64> {
    add_months(ms, years * 12)
}

/// `AddDays` / `AddHours` / ... with a fractional amount, rounded to a millisecond as `DateTimeOffset` does
fn add_ms(ms: i64, amount: f64, unit_ms: f64) -> Option<i64> {
    let delta = (amount * unit_ms).round();
    if !delta.is_finite() || delta.abs() > 4e14 {
        return None;
    }
    in_range(ms + delta as i64)
}

/// `Regex.Match` helper: a run of ASCII digits at `*pos`, with `(\.\d+)?` when `decimal`. Moves `*pos` past it.
fn number(s: &[u8], pos: &mut usize, decimal: bool) -> Option<String> {
    let start = *pos;
    let mut i = start;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return None;
    }
    if decimal && s.get(i) == Some(&b'.') {
        let mut j = i + 1;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > i + 1 {
            i = j;
        }
    }
    *pos = i;
    Some(String::from_utf8_lossy(&s[start..i]).into_owned())
}

/// `^((?<years>\d+)y)?((?<months>\d+)M)?((?<days>\d+(\.\d+)?)d)?((?<hours>..)h)?((?<minutes>..)m)?((?<seconds>..)s)?$` as
/// `[years, months, days, hours, minutes, seconds]`.
fn parse_ago(val: &str) -> Option<[Option<String>; 6]> {
    let s = val.as_bytes();
    let mut pos = 0;
    let mut out: [Option<String>; 6] = Default::default();
    for (slot, (unit, decimal)) in [(b'y', false), (b'M', false), (b'd', true), (b'h', true), (b'm', true), (b's', true)].into_iter().enumerate() {
        let mut p = pos;
        if let Some(n) = number(s, &mut p, decimal)
            && s.get(p) == Some(&unit)
        {
            out[slot] = Some(n);
            pos = p + 1;
        }
    }
    (pos == s.len()).then_some(out)
}

fn parse_double(s: &str) -> Option<f64> {
    s.parse::<f64>().ok()
}

/// lazer: FilterQueryParser.tryUpdateCriteriaRange<T> (the generic overload for `int` and `DateTimeOffset`)
pub fn update_range_exact<T: Copy>(range: &mut OptionalRange<T>, op: Operator, value: T) -> bool {
    match op {
        Operator::NotEqual | Operator::Equal => {
            if op == Operator::NotEqual {
                range.invert_range = true;
            }
            range.is_lower_inclusive = true;
            range.is_upper_inclusive = true;
            range.min = Some(value);
            range.max = Some(value);
        }
        Operator::Greater => {
            range.is_lower_inclusive = false;
            range.min = Some(value);
        }
        Operator::GreaterOrEqual => {
            range.is_lower_inclusive = true;
            range.min = Some(value);
        }
        Operator::Less => {
            range.is_upper_inclusive = false;
            range.max = Some(value);
        }
        Operator::LessOrEqual => {
            range.is_upper_inclusive = true;
            range.max = Some(value);
        }
    }
    true
}

/// lazer: FilterQueryParser.tryUpdateDateAgoRange. `now` is `DateTimeOffset.Now`.
pub fn try_update_date_ago_range(range: &mut OptionalRange<i64>, op: Operator, val: &str, now: i64) -> bool {
    let op = match op {
        // an equality filter on an "ago" value is not supported
        Operator::NotEqual | Operator::Equal => return false,
        // the value is an amount of time back, so `>5d` means "before five days ago"
        Operator::Less => Operator::Greater,
        Operator::LessOrEqual => Operator::GreaterOrEqual,
        Operator::Greater => Operator::Less,
        Operator::GreaterOrEqual => Operator::LessOrEqual,
    };

    let parts = match parse_ago(val) {
        Some(p) => p,
        None => {
            // `^(?<days>\d+(\.\d+)?)$`
            let b = val.as_bytes();
            let mut p = 0;
            match number(b, &mut p, true) {
                Some(n) if p == b.len() => [None, None, Some(n), None, None, None],
                _ => return false,
            }
        }
    };

    // the keys are applied in the order seconds, minutes, hours, days, months, years
    let mut result: Option<i64> = None;
    let mut overflow = false;
    for key in [5usize, 4, 3, 2, 1, 0] {
        let Some(text) = &parts[key] else { continue };
        let Some(length) = parse_double(text) else { return false };
        let cur = result.unwrap_or(now);
        let next = match key {
            5 => add_ms(cur, -length, 1000.0),
            4 => add_ms(cur, -length, 60_000.0),
            3 => add_ms(cur, -length, 3_600_000.0),
            2 => add_ms(cur, -length, 86_400_000.0),
            1 => add_months(cur, -(length as i64)),
            _ => add_years(cur, -(length as i64)),
        };
        match next {
            Some(v) => result = Some(v),
            None => {
                overflow = true;
                break;
            }
        }
    }
    if overflow {
        result = Some(DATE_MIN + 1);
    }
    match result {
        Some(date) => update_range_exact(range, op, date),
        None => false,
    }
}

/// lazer: FilterQueryParser.tryUpdateRankedDateRange (`yyyy`, `yyyy-mm`, `yyyy-mm-dd`, separated by `-`, `/` or `.`)
pub fn try_update_ranked_date_range(range: &mut OptionalRange<i64>, op: Operator, val: &str) -> bool {
    // `^(?<year>\d+)([-/.](?<month>\d+)([-/.](?<day>\d+))?)?$`
    let b = val.as_bytes();
    let mut p = 0;
    let Some(y) = number(b, &mut p, false) else { return false };
    let is_sep = |c: Option<&u8>| matches!(c, Some(b'-' | b'/' | b'.'));
    let (mut month, mut day) = (None, None);
    if is_sep(b.get(p)) {
        p += 1;
        let Some(m) = number(b, &mut p, false) else { return false };
        month = Some(m);
        if is_sep(b.get(p)) {
            p += 1;
            let Some(d) = number(b, &mut p, false) else { return false };
            day = Some(d);
        }
    }
    if p != b.len() {
        return false;
    }
    let to_int = |s: &str| parse_double(s).map(|v| v as i64);
    let Some(year) = to_int(&y) else { return false };
    let month = match month {
        Some(m) => match to_int(&m) {
            Some(v) => Some(v),
            None => return false,
        },
        None => None,
    };
    let day = match day {
        Some(d) => match to_int(&d) {
            Some(v) => Some(v),
            None => return false,
        },
        None => None,
    };

    let from = |y, m, d| date_only(y, m, d);
    range.invert_range = false;
    let result = (|| -> Option<bool> {
        Some(match op {
            Operator::Less => update_range_exact(range, op, from(year, month.unwrap_or(1), day.unwrap_or(1))?),
            Operator::LessOrEqual => {
                if month.is_none() {
                    update_range_exact(range, Operator::Less, add_years(from(year, 1, 1)?, 1)?)
                } else if day.is_none() {
                    update_range_exact(range, Operator::Less, add_months(from(year, month?, 1)?, 1)?)
                } else {
                    update_range_exact(range, Operator::Less, in_range(from(year, month?, day?)? + MS_PER_DAY)?)
                }
            }
            Operator::GreaterOrEqual => update_range_exact(range, op, from(year, month.unwrap_or(1), day.unwrap_or(1))?),
            Operator::Greater => {
                if month.is_none() {
                    update_range_exact(range, Operator::GreaterOrEqual, add_years(from(year, 1, 1)?, 1)?)
                } else if day.is_none() {
                    update_range_exact(range, Operator::GreaterOrEqual, add_months(from(year, month?, 1)?, 1)?)
                } else {
                    update_range_exact(range, Operator::GreaterOrEqual, in_range(from(year, month?, day?)? + MS_PER_DAY)?)
                }
            }
            Operator::NotEqual | Operator::Equal => {
                if op == Operator::NotEqual {
                    range.invert_range = true;
                }
                let (min, max) = if month.is_none() {
                    (from(year, 1, 1)?, add_years(from(year, 1, 1)?, 1)?)
                } else if day.is_none() {
                    (from(year, month?, 1)?, add_months(from(year, month?, 1)?, 1)?)
                } else {
                    let d = from(year, month?, day?)?;
                    (d, in_range(d + MS_PER_DAY)?)
                };
                update_range_exact(range, Operator::GreaterOrEqual, min) && update_range_exact(range, Operator::Less, max)
            }
        })
    })();
    result.unwrap_or(false)
}

/// lazer: FilterQueryParser.tryParseBool
pub fn try_parse_bool(value: &str) -> Option<bool> {
    match value {
        "1" | "yes" => Some(true),
        "0" | "no" => Some(false),
        // `bool.TryParse`: case-insensitive, surrounding white space allowed
        _ => match value.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
    }
}

/// `int.TryParse(value, NumberStyles.None, InvariantCulture)`: digits only
pub fn try_parse_uint(value: &str) -> Option<i32> {
    if value.is_empty() || !value.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    value.parse::<i32>().ok()
}

/// `FilterCriteria.OptionalSet<BeatmapOnlineStatus>`: starts as every value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionalStatusSet {
    pub values: BTreeSet<OnlineStatus>,
}

impl Default for OptionalStatusSet {
    fn default() -> Self {
        OptionalStatusSet { values: OnlineStatus::ALL.into_iter().collect() }
    }
}

impl OptionalStatusSet {
    pub fn is_in_range(&self, v: OnlineStatus) -> bool {
        self.values.contains(&v)
    }

    /// Whether the set excludes any value (the filter is `HasFilter => true` in lazer, but an unrestricted set matches everything).
    pub fn is_restricted(&self) -> bool {
        self.values.len() != OnlineStatus::ALL.len()
    }
}

/// `Enum.TryParse(value, ignoreCase: true)`, then a prefix match on the names. Gives the member's value; a numeric string is any integer.
fn try_parse_status(value: &str) -> Option<i32> {
    let v = value.trim();
    if let Some(m) = OnlineStatus::ALL.iter().find(|m| m.name().eq_ignore_ascii_case(v)) {
        return Some(*m as i32);
    }
    if !v.is_empty() && v.strip_prefix(['-', '+']).unwrap_or(v).bytes().all(|c| c.is_ascii_digit()) && let Ok(n) = v.parse::<i32>() {
        return Some(n);
    }
    // `name.StartsWith(value, true, InvariantCulture)` over `Enum.GetNames`, which orders by the unsigned bit pattern: the negative members come last
    const NAME_ORDER: [OnlineStatus; 9] = [
        OnlineStatus::Pending,
        OnlineStatus::Ranked,
        OnlineStatus::Approved,
        OnlineStatus::Qualified,
        OnlineStatus::Loved,
        OnlineStatus::LocallyModified,
        OnlineStatus::None,
        OnlineStatus::Graveyard,
        OnlineStatus::Wip,
    ];
    NAME_ORDER
        .iter()
        .find(|m| m.name().len() >= value.len() && m.name().is_char_boundary(value.len()) && m.name()[..value.len()].eq_ignore_ascii_case(value))
        .map(|m| *m as i32)
}

/// lazer: FilterQueryParser.TryUpdateCriteriaSet
pub fn try_update_status_set(set: &mut OptionalStatusSet, op: Operator, filter_value: &str) -> bool {
    let mut matching: BTreeSet<OnlineStatus> = BTreeSet::new();
    if filter_value.contains(',') {
        let mut parsed: BTreeSet<OnlineStatus> = BTreeSet::new();
        for part in filter_value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Some(n) = try_parse_status(part) else { return false };
            // a value outside the enum is "parsed" but selects no member
            if let Some(m) = OnlineStatus::ALL.iter().find(|m| **m as i32 == n) {
                parsed.insert(*m);
            }
        }
        match op {
            Operator::Equal => matching.extend(parsed),
            Operator::NotEqual => matching.extend(OnlineStatus::ALL.into_iter().filter(|m| !parsed.contains(m))),
            _ => return false,
        }
    } else {
        let Some(pivot) = try_parse_status(filter_value) else { return false };
        for m in OnlineStatus::ALL {
            let c = (m as i32).cmp(&pivot);
            let keep = match op {
                Operator::Less => c.is_lt(),
                Operator::LessOrEqual => c.is_le(),
                Operator::Equal => c.is_eq(),
                Operator::GreaterOrEqual => c.is_ge(),
                Operator::Greater => c.is_gt(),
                Operator::NotEqual => c.is_ne(),
            };
            if keep {
                matching.insert(m);
            }
        }
    }
    set.values.retain(|v| matching.contains(v));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trip() {
        assert_eq!(date_only(1970, 1, 1), Some(0));
        assert_eq!(date_only(1, 1, 1), Some(DATE_MIN));
        assert_eq!(date_only(2012, 2, 29).map(|d| d / MS_PER_DAY).map(civil_from_days), Some((2012, 2, 29)));
        assert_eq!(date_only(2013, 2, 29), None);
        assert_eq!(add_months(date_only(2012, 1, 31).unwrap(), 1), date_only(2012, 2, 29));
    }
}
