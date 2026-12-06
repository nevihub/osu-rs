//! `NumberFormattingExtensions.ToStandardFormattedString`: the standard text of a number (slider tooltips, labels).
//!
//! lazer: osu.Game/Extensions/NumberFormattingExtensions.cs ToStandardFormattedString, Normalise; osu.Game/Utils/FormatUtils.cs FindPrecision
//!
//! shortcut: the value is rounded to `max_decimal_digits` places by Rust's formatting of the binary value (`Math.Round` of a `decimal` rounds
//! a tie to even; a tie only exists for values that are exact in binary), and the culture is invariant (`.` and `,`).

/// `value.ToStandardFormattedString(maxDecimalDigits, asPercentage)`. `single` is a `float` value (`decimal.CreateTruncating` of a float
/// keeps about seven significant digits), `integer` an `int` one (a percentage of an int maps 0-100 to 0-100%).
pub fn to_standard_formatted_string(value: f64, single: bool, integer: bool, max_decimal_digits: usize, as_percentage: bool) -> String {
    // the value as `decimal.CreateTruncating` sees it
    let exact = if single { format!("{}", value as f32).parse::<f64>().unwrap_or(value) } else { value };
    // `Normalise`: rounded to at most `max_decimal_digits`, trailing zeros dropped; the digits left are the significant ones
    let normalised = format!("{exact:.max_decimal_digits$}");
    let significant = match normalised.split_once('.') {
        Some((_, frac)) => frac.trim_end_matches('0').len(),
        None => 0,
    };
    let mut float_value = exact;
    if as_percentage {
        if integer {
            float_value /= 100.0;
        }
        // `0.` + zeros + `%`: the percent sign multiplies by 100
        let decimals = significant.saturating_sub(2);
        return format!("{:.decimals$}%", float_value * 100.0);
    }
    let rounded = format!("{float_value:.significant$}");
    let negative = rounded.starts_with('-') && rounded.trim_start_matches('-').chars().any(|c| c.is_ascii_digit() && c != '0');
    let abs = format!("{:.significant$}", float_value.abs());
    format!("{}{}", if negative { "-" } else { "" }, group_integer_part(&abs))
}

/// `N` format: the integer part in groups of three.
fn group_integer_part(s: &str) -> String {
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_numbers_keep_their_significant_digits() {
        assert_eq!(to_standard_formatted_string(5.0, false, false, 5, false), "5");
        assert_eq!(to_standard_formatted_string(1.25, false, false, 5, false), "1.25");
        assert_eq!(to_standard_formatted_string(0.1 + 0.2, false, false, 5, false), "0.3");
        assert_eq!(to_standard_formatted_string(1234.5, false, false, 5, false), "1,234.5");
        assert_eq!(to_standard_formatted_string(-0.5, false, false, 5, false), "-0.5");
        assert_eq!(to_standard_formatted_string(-0.000001, false, false, 5, false), "0");
        // a float 0.3 is the decimal 0.3, not 0.30000001192...
        assert_eq!(to_standard_formatted_string(0.3f32 as f64, true, false, 5, false), "0.3");
        assert_eq!(to_standard_formatted_string(0.123456, false, false, 5, false), "0.12346");
    }

    #[test]
    fn percentages() {
        assert_eq!(to_standard_formatted_string(0.45, false, false, 5, true), "45%");
        assert_eq!(to_standard_formatted_string(0.455, false, false, 5, true), "45.5%");
        assert_eq!(to_standard_formatted_string(1.0, false, false, 5, true), "100%");
        assert_eq!(to_standard_formatted_string(0.0, false, false, 5, true), "0%");
        assert_eq!(to_standard_formatted_string(45.0, false, true, 5, true), "45%");
    }

    #[test]
    fn offset_text_uses_one_decimal() {
        assert_eq!(to_standard_formatted_string(-12.34, false, false, 1, false), "-12.3");
        assert_eq!(to_standard_formatted_string(0.04, false, false, 1, false), "0");
    }
}
