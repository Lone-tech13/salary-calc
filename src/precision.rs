//! Exact decimal parsing, final-result rounding and display formatting.
//!
//! Arithmetic keeps its guard digits until a terminal result is produced. This
//! module is the single place that turns such a result into the digits the user
//! sees and that parses decimal text without first passing through a binary
//! floating-point approximation.

use crate::models::Precision;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};

fn from_f64(value: f64) -> Option<Decimal> {
    if !value.is_finite() {
        return None;
    }
    // `f64::to_string()` is the shortest decimal that round-trips to this
    // value. Parsing that text into Decimal avoids exposing a binary tail
    // such as 2387.3123449999998 when the intended sum is 2387.312345.
    Decimal::from_str_exact(&value.to_string()).ok()
}

/// Convert a stored/input numeric value to its shortest decimal text before
/// guard-precision arithmetic. Non-finite guardrails become zero.
pub fn decimal_from_f64(value: f64) -> Decimal {
    from_f64(value).unwrap_or(Decimal::ZERO)
}

pub fn decimal_to_f64(value: Decimal) -> f64 {
    value
        .to_f64()
        .filter(|number| number.is_finite())
        .unwrap_or(0.0)
}

pub fn decimal_unsigned_or_zero(text: &str) -> Decimal {
    decimal_unsigned(text).unwrap_or(Decimal::ZERO)
}

pub fn decimal_signed_or_zero(text: &str) -> Decimal {
    decimal_signed(text).unwrap_or(Decimal::ZERO)
}

fn clean_digits(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect::<String>()
        .replace(',', ".")
        .trim_end_matches('.')
        .to_string()
}

fn decimal_from_clean(cleaned: &str, negative: bool) -> Option<Decimal> {
    if cleaned.is_empty() || !cleaned.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let unsigned = if cleaned.starts_with('.') {
        format!("0{cleaned}")
    } else {
        cleaned.to_string()
    };
    let signed = if negative {
        format!("-{unsigned}")
    } else {
        unsigned
    };
    Decimal::from_str_exact(&signed).ok()
}

/// Unsigned input shared by money and hours fields. Invalid text is zero, as
/// in the input sanitizer; validation of editable rates lives separately.
pub fn decimal_unsigned(text: &str) -> Option<Decimal> {
    decimal_from_clean(&clean_digits(text), false)
}

/// Signed input keeps one leading minus, like the other-payments editor.
pub fn decimal_signed(text: &str) -> Option<Decimal> {
    let trimmed = text.trim();
    let negative = trimmed.starts_with('-') || trimmed.starts_with('−') || trimmed.starts_with('–');
    decimal_from_clean(&clean_digits(trimmed), negative)
}

pub fn round_decimal(value: Decimal, precision: Precision) -> Decimal {
    let rounded = value.round_dp_with_strategy(
        precision.decimals(),
        RoundingStrategy::MidpointAwayFromZero,
    );
    // Do not display a negative zero when a tiny negative value rounded away.
    if rounded.is_zero() {
        Decimal::ZERO
    } else {
        rounded
    }
}

/// Round a guard-precision computed value once, on its way to `Stats`.
pub fn round_f64(value: f64, precision: Precision) -> f64 {
    from_f64(value)
        .map(|decimal| round_decimal(decimal, precision))
        .and_then(|decimal| decimal.to_f64())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
}

/// Terminal value rounded half away from zero and converted back to the
/// storage/numeric type. Negative values round symmetrically.
pub fn terminal(value: f64, precision: Precision) -> f64 {
    round_f64(value, precision)
}

fn fixed_plain(rounded: Decimal, places: usize) -> String {
    let mut text = format!("{rounded:.places$}");
    if text.starts_with('-') {
        // Caller handles the sign; this also covers negative values that
        // rounded to a very small non-zero magnitude.
        text.remove(0);
    }
    if let Some((integer, fraction)) = text.split_once('.') {
        let mut fraction = fraction.to_string();
        while fraction.len() < places {
            fraction.push('0');
        }
        fraction.truncate(places);
        if places == 0 {
            integer.to_string()
        } else {
            format!("{integer}.{fraction}")
        }
    } else if places == 0 {
        text
    } else {
        format!("{text}.{}", "0".repeat(places))
    }
}

fn group_integer(integer: &str) -> String {
    let mut chunks = Vec::new();
    let mut end = integer.len();
    while end > 0 {
        let start = end.saturating_sub(3);
        chunks.push(&integer[start..end]);
        end = start;
    }
    chunks.reverse();
    chunks.join(" ")
}

/// Exact terminal money string with exactly `precision.decimals()` digits
/// after the decimal comma. Grouping uses ordinary spaces and the minus is the
/// same Unicode minus as the rest of the ledger.
pub fn fmt_decimal_money(value: Decimal, precision: Precision) -> String {
    let places = precision.decimals() as usize;
    let rounded = round_decimal(value, precision);
    let negative = rounded.is_sign_negative() && !rounded.is_zero();
    let plain = fixed_plain(rounded.abs(), places);
    let (integer, fraction) = plain.split_once('.').unwrap_or((&plain, ""));
    let sign = if negative { "−" } else { "" };
    format!("{sign}{},{fraction}", group_integer(integer))
}

pub fn fmt_money(value: f64, precision: Precision) -> String {
    let decimal = from_f64(value).unwrap_or(Decimal::ZERO);
    fmt_decimal_money(decimal, precision)
}

/// Hours are compact: at most the selected number of decimals and no trailing
/// zeros. This keeps whole hours readable while still showing every selected
/// digit of a norm such as 169.33333.
pub fn fmt_decimal_hours(value: Decimal, precision: Precision) -> String {
    let rounded = round_decimal(value, precision);
    let negative = rounded.is_sign_negative() && !rounded.is_zero();
    let places = precision.decimals() as usize;
    let plain = fixed_plain(rounded.abs(), places);
    let trimmed = if plain.contains('.') {
        plain.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        plain
    };
    let sign = if negative { "−" } else { "" };
    format!("{sign}{trimmed}")
}

pub fn fmt_hours(value: f64, precision: Precision) -> String {
    let decimal = from_f64(value).unwrap_or(Decimal::ZERO);
    fmt_decimal_hours(decimal, precision)
}

/// Unformatted value for prefilling an editable numeric field.
pub fn edit_decimal(value: Decimal, precision: Precision) -> String {
    let rounded = round_decimal(value, precision);
    let places = precision.decimals() as usize;
    let plain = fixed_plain(rounded.abs(), places);
    let trimmed = if plain.contains('.') {
        plain.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        plain
    };
    if rounded.is_sign_negative() && !rounded.is_zero() {
        format!("-{trimmed}")
    } else {
        trimmed
    }
}

pub fn edit_hours(value: f64, precision: Precision) -> String {
    edit_decimal(from_f64(value).unwrap_or(Decimal::ZERO), precision)
}

/// Parse and round a positive take-home target to the selected precision.
pub fn parse_hourly_target(text: &str, precision: Precision) -> Option<f64> {
    if !text
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\t' | '\n' | '\r'))
    {
        return None;
    }
    let value = decimal_unsigned(text)?;
    if value <= Decimal::ZERO {
        return None;
    }
    let rounded = round_decimal(value, precision);
    if rounded > Decimal::ZERO {
        rounded.to_f64().filter(|v| v.is_finite())
    } else {
        None
    }
}

/// Parse and round a manual average norm, retaining the existing 0.01..=744
/// accepted range after rounding.
pub fn parse_monthly_norm(text: &str, precision: Precision) -> Option<f64> {
    if !text
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\t' | '\n' | '\r'))
    {
        return None;
    }
    let value = decimal_unsigned(text)?;
    let rounded = round_decimal(value, precision);
    if rounded >= Decimal::new(1, 2) && rounded <= Decimal::from(744) {
        rounded.to_f64().filter(|v| v.is_finite())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P3: Precision = Precision::Thousandths;
    const P4: Precision = Precision::TenThousandths;
    const P5: Precision = Precision::HundredThousandths;

    #[test]
    fn confirmed_example_matches_all_three_precisions() {
        assert_eq!(fmt_money(2387.312345, P3), "2 387,312");
        assert_eq!(fmt_money(2387.312345, P4), "2 387,3123");
        assert_eq!(fmt_money(2387.312345, P5), "2 387,31235");
    }

    #[test]
    fn decimal_text_rounds_half_away_without_binary_artifacts() {
        assert_eq!(fmt_decimal_money(Decimal::from_str_exact("1.00005").unwrap(), P4), "1,0001");
        assert_eq!(fmt_decimal_money(Decimal::from_str_exact("-1.00005").unwrap(), P4), "−1,0001");
        assert_eq!(fmt_decimal_money(Decimal::from_str_exact("167.2565").unwrap(), P3), "167,257");
        assert_eq!(fmt_decimal_money(Decimal::from_str_exact("-167.2565").unwrap(), P3), "−167,257");
    }

    #[test]
    fn zero_and_values_that_round_to_zero_do_not_show_negative_zero() {
        for value in ["0", "-0", "-0.0000001"] {
            let decimal = Decimal::from_str_exact(value).unwrap();
            assert_eq!(fmt_decimal_money(decimal, P4), "0,0000", "{value}");
            assert_eq!(fmt_decimal_hours(decimal, P4), "0", "{value}");
            assert_eq!(edit_decimal(decimal, P4), "0", "{value}");
        }
    }

    #[test]
    fn money_has_fixed_selected_digits_grouping_and_unicode_minus() {
        assert_eq!(fmt_money(1548.0, P4), "1 548,0000");
        assert_eq!(fmt_money(-18.5, P3), "−18,500");
        assert_eq!(fmt_money(1234567.89012, P5), "1 234 567,89012");
        assert_eq!(fmt_money(f64::NAN, P4), "0,0000");
        assert_eq!(fmt_money(f64::INFINITY, P4), "0,0000");
    }

    #[test]
    fn hours_are_compact_at_the_selected_precision() {
        let n = Decimal::new(169_333_333, 6); // 169.333333
        assert_eq!(fmt_decimal_hours(n, P3), "169.333");
        assert_eq!(fmt_decimal_hours(n, P4), "169.3333");
        assert_eq!(fmt_decimal_hours(n, P5), "169.33333");
        assert_eq!(fmt_money(7.5, P4), "7,5000");
        assert_eq!(fmt_hours(7.5, P4), "7.5");
        assert_eq!(fmt_hours(8.0, P5), "8");
        assert_eq!(edit_hours(5.01230, P5), "5.0123");
        assert_eq!(edit_hours(5.012345, P4), "5.0123");
    }

    #[test]
    fn parsers_accept_both_decimal_separators_and_signed_amounts() {
        assert_eq!(decimal_unsigned("1 500,00"), Some(Decimal::from(1500)));
        assert_eq!(decimal_unsigned("10."), Some(Decimal::from(10)));
        assert_eq!(decimal_unsigned(""), None);
        assert_eq!(decimal_unsigned("abc"), None);
        assert_eq!(decimal_signed("-100"), Some(Decimal::from(-100)));
        assert_eq!(decimal_signed("−100,50"), Some(Decimal::new(-10050, 2)));
        assert_eq!(decimal_signed("1 500,00"), Some(Decimal::from(1500)));
        assert_eq!(decimal_signed("-"), None);
    }

    #[test]
    fn target_accepts_selected_digits_and_rejects_values_that_round_to_zero() {
        assert_eq!(parse_hourly_target("10", P4), Some(10.0));
        assert_eq!(parse_hourly_target("12,345", P3), Some(12.345));
        assert_eq!(parse_hourly_target("12,3456", P4), Some(12.3456));
        assert_eq!(parse_hourly_target("12,345678", P4), Some(12.3457));
        assert_eq!(parse_hourly_target("12,345678", P5), Some(12.34568));
        assert_eq!(parse_hourly_target("0.0001", P3), None);
        assert_eq!(parse_hourly_target("0.0001", P4), Some(0.0001));
        for invalid in ["", "0", "-5", "−5", "abc", "1e999", "99999999999999999999999999999999999999999"] {
            assert_eq!(parse_hourly_target(invalid, P5), None, "{invalid}");
        }
    }

    #[test]
    fn manual_norm_uses_selected_digits_and_keeps_bounds() {
        assert_eq!(parse_monthly_norm("168", P4), Some(168.0));
        assert_eq!(parse_monthly_norm(" 168,25 ", P4), Some(168.25));
        assert_eq!(parse_monthly_norm("167.2565", P3), Some(167.257));
        assert_eq!(parse_monthly_norm("167.25655", P4), Some(167.2566));
        assert_eq!(parse_monthly_norm("167.25655", P5), Some(167.25655));
        assert_eq!(parse_monthly_norm("744", P5), Some(744.0));
        assert_eq!(parse_monthly_norm("0.01", P5), Some(0.01));
        for invalid in ["", "0", "0.004", "-5", "744.01", "abc", "168h", "1e999"] {
            assert_eq!(parse_monthly_norm(invalid, P5), None, "{invalid}");
        }
    }
}
