//! `DrawableDate`'s text: Humanizer's `DateTimeOffset.Humanize()` ("3 days ago") and the date tooltip.
//!
//! lazer: osu.Game/Graphics/DrawableDate.cs DrawableDate.HumanisedDate, osu.Game/Utils/HumanizerUtils.cs HumanizerUtils.Humanize,
//! osu.Game/Graphics/DrawableDate.cs DateTooltip (`osu.Game/Graphics/Cursor/...`)
//!
//! Humanizer's `DefaultDateTimeHumanizeStrategy` with the English formatter. PROVEN: the oracle shows "2027 years ago" for a date of
//! 0001-01-01 (years = floor(days / 365)). STRONG (from Humanizer's source as remembered, the package ships no source here): the
//! second, minute, hour, day and month steps. LEAD: the 29.5-day month divisor and the 28 to 30 day month special case.

const MS_PER_DAY: i64 = 86_400_000;

/// Days since 1970-01-01 -> `(year, month, day)` (Howard Hinnant's `civil_from_days`).
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `date.Humanize()` against `now`, both ms since 1970 (UTC).
pub fn humanize(date_ms: i64, now_ms: i64) -> String {
    let future = date_ms > now_ms;
    let ms = (now_ms - date_ms).abs();
    let tense = |s: String| if future { format!("{s} from now") } else { format!("{s} ago") };
    let secs = ms / 1000;
    let mins = secs / 60;
    let hours = mins / 60;
    let days_f = ms as f64 / MS_PER_DAY as f64;
    if ms < 1000 {
        return "now".into();
    }
    if secs < 60 {
        return tense(if secs == 1 { "one second".into() } else { format!("{secs} seconds") });
    }
    if secs < 120 {
        return tense("a minute".into());
    }
    if mins < 60 {
        return tense(format!("{mins} minutes"));
    }
    if mins < 120 {
        return tense("an hour".into());
    }
    if hours < 24 {
        return tense(format!("{hours} hours"));
    }
    if hours < 48 {
        // `Math.Abs((comparisonBase.Date - input.Date).Days)`: calendar days apart
        let d = (now_ms.div_euclid(MS_PER_DAY) - date_ms.div_euclid(MS_PER_DAY)).abs();
        return if d == 1 { if future { "tomorrow".into() } else { "yesterday".into() } } else { tense(format!("{d} days")) };
    }
    if days_f < 28.0 {
        return tense(format!("{} days", ms / MS_PER_DAY));
    }
    if days_f < 345.0 {
        let months = (days_f / 29.5).floor() as i64;
        return tense(if months <= 1 { "a month".into() } else { format!("{months} months") });
    }
    let years = ((days_f / 365.0).floor() as i64).max(1);
    tense(if years == 1 { "one year".into() } else { format!("{years} years") })
}

/// `now` in ms since 1970 (UTC).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

thread_local! {
    static NOW_OVERRIDE: std::cell::Cell<Option<i64>> = const { std::cell::Cell::new(None) };
}

/// Pins the clock the date labels read (tests; `None` goes back to the system clock).
pub fn set_now_override(ms: Option<i64>) {
    NOW_OVERRIDE.with(|n| n.set(ms));
}

/// The clock of the date labels: the override or `now_ms()`.
pub fn current_now_ms() -> i64 {
    NOW_OVERRIDE.with(|n| n.get()).unwrap_or_else(now_ms)
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `DateTime.AddMonths` on ms since 1970 (the day is clamped to the month's length).
fn add_months(ms: i64, n: i64) -> i64 {
    let (y, m, d) = civil_from_days(ms.div_euclid(MS_PER_DAY));
    let total = y * 12 + (m - 1) + n;
    let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    let (ey, em) = if nm == 12 { (ny + 1, 1) } else { (ny, nm + 1) };
    let dim = days_from_civil(ey, em, 1) - days_from_civil(ny, nm, 1);
    days_from_civil(ny, nm, d.min(dim)) * MS_PER_DAY + ms.rem_euclid(MS_PER_DAY)
}

/// Humanizer's `ToQuantity` with a regular plural ("1 sec", "5 secs").
fn quantity(n: i64, unit: &str) -> String {
    if n == 1 { format!("{n} {unit}") } else { format!("{n} {unit}s") }
}

/// `date.ToShortRelativeTime(TimeSpan.FromSeconds(30))` (the leaderboard's `DateLabel`).
// lazer: osu.Game/Extensions/TimeDisplayExtensions.cs ToShortRelativeTime
// shortcut: "just now" for `CommonStrings.TimeNow` is osu-web's string, from memory (the web resources are not in the source tree)
pub fn short_relative(date_ms: i64, now_ms: i64) -> String {
    if date_ms.div_euclid(MS_PER_DAY) == DEFAULT_DATE_MS.div_euclid(MS_PER_DAY) {
        return "-".into();
    }
    let diff = now_ms - date_ms;
    if diff < 30_000 {
        return "just now".into();
    }
    if diff < 60_000 {
        return quantity(diff / 1000, "sec");
    }
    if diff < 3_600_000 {
        return quantity(diff / 60_000, "min");
    }
    if diff < MS_PER_DAY {
        return quantity(diff / 3_600_000, "hr");
    }
    if date_ms > add_months(now_ms, -1) {
        return if diff < 2 * MS_PER_DAY { "1dy".into() } else { format!("{}dys", diff / MS_PER_DAY) };
    }
    for months in 1..=11 {
        if date_ms > add_months(now_ms, -(months + 1)) {
            return if months == 1 { "1mo".into() } else { format!("{months}mos") };
        }
    }
    let mut years = 1;
    while date_ms <= add_months(now_ms, -12 * (years + 1)) {
        years += 1;
    }
    if years == 1 { "1yr".into() } else { format!("{years}yrs") }
}

/// `0001-01-01` (`default(DateTimeOffset)`) in ms since 1970.
pub const DEFAULT_DATE_MS: i64 = -62_135_596_800_000;

/// `DateTooltip`'s text: the full date, `Date.ToString("d MMMM yyyy ")` over `"HH:mm:ss"` (UTC here: there is no time zone data in the port).
pub fn full_date(date_ms: i64) -> (String, String) {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (y, m, d) = civil_from_days(date_ms.div_euclid(MS_PER_DAY));
    let rem = date_ms.rem_euclid(MS_PER_DAY) / 1000;
    (format!("{d} {} {y} ", MONTHS[(m - 1) as usize]), format!("{:02}:{:02}:{:02}", rem / 3600, rem / 60 % 60, rem % 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_date_is_2027_years_ago_in_the_oracle_run() {
        // the oracle printed "2027 years ago" on 2026-12-06
        let now = 1_796_515_200_000; // 2026-12-06 00:00 UTC
        assert_eq!(humanize(DEFAULT_DATE_MS, now), "2027 years ago");
    }

    #[test]
    fn steps() {
        let now = 1_700_000_000_000;
        assert_eq!(humanize(now - 500, now), "now");
        assert_eq!(humanize(now - 30_000, now), "30 seconds ago");
        assert_eq!(humanize(now - 90_000, now), "a minute ago");
        assert_eq!(humanize(now - 10 * 60_000, now), "10 minutes ago");
        assert_eq!(humanize(now - 3 * 3_600_000, now), "3 hours ago");
        assert_eq!(humanize(now - 3 * MS_PER_DAY, now), "3 days ago");
        assert_eq!(humanize(now - 100 * MS_PER_DAY, now), "3 months ago");
        assert_eq!(humanize(now - 400 * MS_PER_DAY, now), "one year ago");
        assert_eq!(humanize(now - 800 * MS_PER_DAY, now), "2 years ago");
    }

    #[test]
    fn short_relative_steps() {
        let now = 1_700_000_000_000;
        assert_eq!(short_relative(now - 10_000, now), "just now");
        assert_eq!(short_relative(now - 45_000, now), "45 secs");
        assert_eq!(short_relative(now - 5 * 60_000, now), "5 mins");
        assert_eq!(short_relative(now - 3_600_000, now), "1 hr");
        assert_eq!(short_relative(now - 3 * 3_600_000, now), "3 hrs");
        assert_eq!(short_relative(now - MS_PER_DAY - 1000, now), "1dy");
        assert_eq!(short_relative(now - 3 * MS_PER_DAY - 12 * 3_600_000, now), "3dys");
        assert_eq!(short_relative(now - 45 * MS_PER_DAY, now), "1mo");
        assert_eq!(short_relative(now - 200 * MS_PER_DAY, now), "6mos");
        assert_eq!(short_relative(now - 400 * MS_PER_DAY, now), "1yr");
        assert_eq!(short_relative(now - 800 * MS_PER_DAY, now), "2yrs");
        assert_eq!(short_relative(DEFAULT_DATE_MS, now), "-");
    }

    #[test]
    fn full_date_text() {
        assert_eq!(full_date(1_700_000_000_000), ("14 November 2023 ".to_string(), "22:13:20".to_string()));
    }
}
