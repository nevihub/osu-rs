//! The local scores of the selected difficulty, as the left panel of the song select lists them (stable's "Local Ranking").
//!
//! The app owns the score files; the menu only draws the rows it is given, best first.

/// One row of the local ranking. All text is ready to show except the date, which is turned into "3 days ago" at draw time.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreRow {
    /// Grade: `X`, `XH`, `S`, `SH`, `A`, `B`, `C` or `D`.
    pub rank: String,
    pub name: String,
    pub score: u64,
    pub combo: u32,
    /// 0..1.
    pub accuracy: f64,
    /// Mod codes with no spaces (`HDDT`); empty for no mods.
    pub mods: String,
    /// When it was played, milliseconds since 1970 (UTC).
    pub date_ms: i64,
}

/// 1234567 -> "1,234,567".
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "just now", "5 minutes ago", "3 days ago" ... (stable's local ranking shows the age like this).
pub fn ago(now_ms: i64, then_ms: i64) -> String {
    let s = ((now_ms - then_ms) / 1000).max(0);
    let (n, unit) = match s {
        0..=59 => return "just now".into(),
        60..=3599 => (s / 60, "minute"),
        3600..=86_399 => (s / 3600, "hour"),
        86_400..=2_591_999 => (s / 86_400, "day"),
        2_592_000..=31_535_999 => (s / 2_592_000, "month"),
        _ => (s / 31_536_000, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_get_commas() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn ages_read_like_stable() {
        assert_eq!(ago(100_000, 100_000), "just now");
        assert_eq!(ago(200_000, 100_000), "1 minute ago");
        assert_eq!(ago(10_000_000, 0), "2 hours ago");
        assert_eq!(ago(3 * 86_400_000, 0), "3 days ago");
        assert_eq!(ago(0, 5_000), "just now", "a date in the future is just now");
    }
}
