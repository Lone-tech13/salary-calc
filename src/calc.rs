use chrono::{Datelike, NaiveDate, Weekday};
use std::collections::BTreeMap;
use crate::models::{
    AppState, CustomHoliday, DayEntry, HoursBasis, Month, MonthData, Payment, PaymentFrequency, Precision,
    TaxSettings, WorkSchedule,
};
use crate::holidays;
use crate::precision::{self, decimal_from_f64, decimal_signed_or_zero, decimal_to_f64, decimal_unsigned_or_zero, round_decimal, terminal};
use rust_decimal::Decimal;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IncomeMode {
    /// A non-empty manual GROSS is the final monthly total.
    ManualGross,
    /// GROSS is accrued from base, paid overtime and other payments.
    BaseAccrual,
    /// GROSS is derived from the saved net hourly target (legacy or explicit).
    HourlyTarget,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OvertimeRateSource {
    /// The old proportional share of the entered/generated gross.
    DerivedShare,
    /// The user's own gross overtime rate multiplied by the RATE coefficient.
    ManualGrossRate,
    /// Base accrual without a user-supplied rate: hours are tracked, pay is zero.
    Unpaid,
    /// Opt-in automatic mode: own rate mirrors the calculated regular GROSS
    /// hourly rate instead of using the saved manual entry.
    LinkedToHourly,
}

pub struct Stats {
    /// Final monthly gross for the active income mode. In ManualGross it is
    /// the entered total; in BaseAccrual it is base + overtime pay + payments;
    /// in HourlyTarget it is derived from the net hourly target.
    pub gross: f64,
    /// True when `gross` was derived from `MonthData::net_hourly_target`.
    pub gross_derived: bool,
    pub income_mode: IncomeMode,
    pub overtime_rate_source: OvertimeRateSource,
    pub working_days: u32,
    /// Regular hours selected for hourly accounting: either the actual
    /// timesheet hours or the resolved average monthly norm.
    pub working_hours: f64,
    /// Regular hours actually present in the month's timesheet, regardless of
    /// which accounting basis the month selects.
    pub actual_working_hours: f64,
    pub overtime_hours: f64,
    pub overtime_rate: f64,
    /// Overtime gross pay for the active mode.
    pub overtime_pay: f64,
    pub total_hours: f64,
    pub net: f64,
    pub ndfl: f64,
    pub fszen: f64,
    pub union: f64,
    pub deduction: f64,
    /// Reference gross share of the entered Gross attributable to regular working hours.
    #[allow(dead_code)]
    pub working_hours_pay: f64,
    /// Legacy pools used by the derived/manual-share hourly model. In the new
    /// component modes these mirror the regular gross and reference net pools.
    #[allow(dead_code)]
    pub gross_hours_pool: f64,
    /// After-tax hours-only pool used for the net hourly rate.
    #[allow(dead_code)]
    pub hours_net_pool: f64,
    /// Reference take-home pay for one regular hour in the active mode.
    pub net_hourly_rate: f64,
    /// Gross pay for one regular hour, before withholding.
    pub gross_hourly_rate: f64,
    /// After-tax reference for overtime under the flat withholding factor.
    pub net_overtime_pay: f64,
    /// Other payments before taxes.
    #[allow(dead_code)]
    pub payments_gross: f64,
    /// Taxes withheld from other payments.
    pub payments_tax: f64,
    /// Positive gross of payments whose `taxed` flag is enabled. This is the
    /// base for the effective percentage shown next to the payments tax.
    pub payments_taxable_gross: f64,
    /// Other payments contribution to NET (gross minus payment taxes).
    #[allow(dead_code)]
    pub payments_net: f64,
}

/// Where the average monthly norm for a year came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AverageNormSource {
    Auto,
    Custom,
}

/// Resolved average-hours basis for one calendar year.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AverageNorm {
    /// Planned regular hours for all twelve months, before division.
    pub annual_hours: f64,
    /// Automatic norm rounded to hundredths of an hour.
    pub auto_monthly_hours: f64,
    /// Effective norm used for display and formulas.
    pub monthly_hours: f64,
    pub source: AverageNormSource,
}

pub fn parse_money(text: &str) -> f64 {
    use rust_decimal::prelude::ToPrimitive;
    precision::decimal_unsigned(text).and_then(|value| value.to_f64()).unwrap_or(0.0)
}

/// Money parser that keeps a leading minus sign (used for other payments / fines).
pub fn parse_signed_money(text: &str) -> f64 {
    use rust_decimal::prelude::ToPrimitive;
    precision::decimal_signed(text).and_then(|value| value.to_f64()).unwrap_or(0.0)
}

#[cfg(test)]
pub fn fmt_byr(v: f64) -> String {
    let neg = v < 0.0;
    let s = format!("{:.2}", v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, "00"));
    let chars: Vec<char> = int.chars().collect();
    let mut chunks = Vec::new();
    let mut i = chars.len();
    while i > 0 {
        let start = i.saturating_sub(3);
        chunks.push(chars[start..i].iter().collect::<String>());
        i = start;
    }
    chunks.reverse();
    let sign = if neg { "−" } else { "" };
    format!("{sign}{},{frac}", chunks.join(" "))
}

/// Compact hour formatting: up to two decimals, no trailing zeros.
#[cfg(test)]
pub fn fmt_hours(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    if !rounded.is_finite() { return "0".to_string(); }
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{}", rounded.round() as i64)
    } else {
        let s = format!("{:.2}", rounded);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Format a fraction as a compact percentage with at most two decimals.
pub fn fmt_percent(rate: f64) -> String {
    if !rate.is_finite() {
        return "0%".to_string();
    }
    let pct = rate * 100.0;
    if !pct.is_finite() {
        return "0%".to_string();
    }
    let rounded = (pct * 100.0).round() / 100.0;
    if rounded == 0.0 {
        return "0%".to_string();
    }
    let formatted = format!("{rounded:.2}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    format!("{trimmed}%")
}

/// Parse an editable hourly target. Only a finite positive amount is accepted,
/// normalized to cents so the displayed rate matches what was entered.
#[cfg(test)]
pub fn parse_hourly_target(text: &str) -> Option<f64> {
    if !text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\t' | '\n' | '\r')) {
        return None;
    }
    let value = parse_money(text);
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let rounded = round2(value);
    if rounded.is_finite() && rounded > 0.0 {
        Some(rounded)
    } else {
        None
    }
}

#[cfg(test)]
fn normalize_monthly_norm(value: f64) -> Option<f64> {
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let rounded = round2(value);
    if rounded.is_finite() && (0.01..=744.0).contains(&rounded) {
        Some(rounded)
    } else {
        None
    }
}

/// Parse a manual average monthly norm in hours. Accepts the same decimal
/// separators as other numeric inputs and normalizes to hundredths of an hour.
/// A monthly average cannot exceed 31 days × 24 hours.
#[cfg(test)]
pub fn parse_monthly_norm(text: &str) -> Option<f64> {
    if !text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\t' | '\n' | '\r')) {
        return None;
    }
    normalize_monthly_norm(parse_money(text))
}

fn weekday_idx(w: Weekday) -> usize {
    match w {
        Weekday::Mon => 0, Weekday::Tue => 1, Weekday::Wed => 2,
        Weekday::Thu => 3, Weekday::Fri => 4, Weekday::Sat => 5, Weekday::Sun => 6,
    }
}

/// Maximum overtime on one calendar date. Calendar weekdays (Mon-Fri) allow
/// four hours, Saturday and Sunday allow twelve. A holiday does not change
/// the weekday limit.
pub fn overtime_day_limit(year: i32, month: Month, day: u8) -> f64 {
    let date = NaiveDate::from_ymd_opt(year, month.index() + 1, day as u32)
        .expect("day belongs to the month");
    if weekday_idx(date.weekday()) >= 5 { 12.0 } else { 4.0 }
}

#[cfg(test)]
fn round2(v: f64) -> f64 { (v * 100.0).round() / 100.0 }

#[derive(Clone, Copy, Debug)]
pub struct DayInfo {
    pub day: u8,
    /// 0 = Monday ... 6 = Sunday
    pub weekday_idx: usize,
    pub holiday: bool,
    pub work_hours: f64,
    pub overtime_hours: f64,
}
impl DayInfo {
    /// Calendar working day: Monday-Friday, not a holiday and non-zero working hours.
    pub fn is_working(&self) -> bool {
        self.weekday_idx < 5 && !self.holiday && self.work_hours > 0.0
    }
    /// Weekend for the payment periodicity: Sat/Sun, an enabled holiday or a weekday with 0 working hours.
    pub fn is_weekend_for_periodicity(&self) -> bool {
        self.weekday_idx >= 5 || self.holiday || self.work_hours <= 0.0
    }
}

fn make_day_info(
    md: &MonthData, month: Month, year: i32, schedule: &WorkSchedule, day: u8,
) -> DayInfo {
    make_day_info_with_custom(md, month, year, schedule, day, &[])
}

fn make_day_info_with_custom(
    md: &MonthData, month: Month, year: i32, schedule: &WorkSchedule, day: u8,
    custom: &[CustomHoliday],
) -> DayInfo {
    let date = NaiveDate::from_ymd_opt(year, month.index() + 1, day as u32)
        .expect("day belongs to the month");
    let wi = weekday_idx(date.weekday());
    let holiday = holidays::is_enabled_with_custom(md, year, month, day, custom);
    let entry = md.days.get(&day);
    // Weekends and enabled holidays default to zero hours; only weekdays take hours from the weekly schedule.
    let default_work = if holiday || wi >= 5 { 0.0 } else { schedule.hours[wi] as f64 };
    let mut work_hours = if holiday {
        0.0
    } else {
        entry.and_then(|e| e.work_hours).unwrap_or(default_work)
    };
    if !work_hours.is_finite() || work_hours < 0.0 { work_hours = 0.0; }
    let mut overtime_hours = entry.map(|e| e.overtime_hours).unwrap_or(0.0);
    if !overtime_hours.is_finite() || overtime_hours < 0.0 { overtime_hours = 0.0; }
    overtime_hours = overtime_hours.min(overtime_day_limit(year, month, day));
    DayInfo { day, weekday_idx: wi, holiday, work_hours, overtime_hours }
}

pub fn month_days(md: &MonthData, month: Month, year: i32, schedule: &WorkSchedule) -> Vec<DayInfo> {
    month_days_with_custom(md, month, year, schedule, &[])
}

pub fn month_days_with_custom(
    md: &MonthData, month: Month, year: i32, schedule: &WorkSchedule,
    custom: &[CustomHoliday],
) -> Vec<DayInfo> {
    (1..=month.days_in_month(year))
        .map(|day| make_day_info_with_custom(md, month, year, schedule, day, custom))
        .collect()
}

/// Resolve the average monthly norm for `year`.
///
/// Automatic mode sums the planned regular hours of all twelve months using
/// the current weekly schedule and each month's holiday toggles. Explicit
/// timesheet overrides and overtime are deliberately excluded: they describe
/// an actual month, not its planned norm. The displayed, rounded value is the
/// one supplied to calculations.
pub fn resolve_average_norm_with_precision(
    year: i32,
    months: &BTreeMap<String, MonthData>,
    schedule: &WorkSchedule,
    overrides: &BTreeMap<i32, f64>,
    precision: Precision,
) -> AverageNorm {
    resolve_average_norm_with_custom(year, months, schedule, overrides, precision, &[])
}

pub fn resolve_average_norm_with_custom(
    year: i32,
    months: &BTreeMap<String, MonthData>,
    schedule: &WorkSchedule,
    overrides: &BTreeMap<i32, f64>,
    precision: Precision,
    custom: &[CustomHoliday],
) -> AverageNorm {
    let mut annual_decimal = Decimal::ZERO;
    for month in Month::ALL {
        let mut calendar = MonthData::new_default();
        if let Some(saved) = months.get(&AppState::month_key(year, month)) {
            calendar.holiday_overrides = saved.holiday_overrides.clone();
        }
        annual_decimal += month_days_with_custom(&calendar, month, year, schedule, custom)
            .iter()
            .fold(Decimal::ZERO, |sum, day| sum + decimal_from_f64(day.work_hours));
    }
    let annual_hours = decimal_to_f64(annual_decimal);
    let auto_monthly_hours = decimal_to_f64(round_decimal(annual_decimal / Decimal::from(12), precision));
    let custom = overrides.get(&year).copied().map(|value| round_decimal(decimal_from_f64(value), precision));
    let custom = custom.filter(|value| {
        *value >= Decimal::new(1, 2) && *value <= Decimal::from(744)
    }).map(decimal_to_f64);
    let custom = custom.filter(|value| value.is_finite() && (0.01..=744.0).contains(value));
    match custom {
        Some(monthly_hours) => AverageNorm {
            annual_hours,
            auto_monthly_hours,
            monthly_hours,
            source: AverageNormSource::Custom,
        },
        None => AverageNorm {
            annual_hours,
            auto_monthly_hours,
            monthly_hours: auto_monthly_hours,
            source: AverageNormSource::Auto,
        },
    }
}

#[cfg(test)]
pub fn resolve_average_norm(
    year: i32,
    months: &BTreeMap<String, MonthData>,
    schedule: &WorkSchedule,
    overrides: &BTreeMap<i32, f64>,
) -> AverageNorm {
    resolve_average_norm_with_precision(year, months, schedule, overrides, Precision::TenThousandths)
}

/// Weekday index of the first day of the month (0 = Monday).
pub fn first_weekday_idx(year: i32, month: Month) -> usize {
    let date = NaiveDate::from_ymd_opt(year, month.index() + 1, 1)
        .expect("valid first day of month");
    weekday_idx(date.weekday())
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PaymentsBreakdown {
    pub gross: f64,
    /// Positive gross of payments marked as taxable, before their taxes.
    pub taxable_gross: f64,
    pub ndfl: f64,
    pub fszn: f64,
    pub union: f64,
    pub tax: f64,
    pub net: f64,
}

/// How many times the payment amount occurs in the month.
pub fn payment_occurrences(p: &Payment, days: &[DayInfo], days_in_month: u8) -> u32 {
    match p.frequency {
        PaymentFrequency::Monthly => 1,
        PaymentFrequency::Weekdays => days.iter().filter(|d| d.is_working()).count() as u32,
        PaymentFrequency::Weekends => days.iter().filter(|d| d.is_weekend_for_periodicity()).count() as u32,
        PaymentFrequency::Custom => p.custom_days.iter()
            .filter(|d| **d >= 1 && **d <= days_in_month)
            .count() as u32,
    }
}

/// Aggregate all enabled other payments of the month, including their flat-rate taxes.
#[cfg(test)]
pub fn compute_payments_with_precision(
    md: &MonthData, days: &[DayInfo], days_in_month: u8, tax: &TaxSettings,
    precision: Precision,
) -> PaymentsBreakdown {
    let mut out = PaymentsBreakdown::default();
    for p in &md.payments {
        if !p.enabled { continue; }
        let amount = terminal(parse_signed_money(&p.amount), precision);
        if amount == 0.0 { continue; }
        let occurrences = payment_occurrences(p, days, days_in_month) as f64;
        if occurrences <= 0.0 { continue; }
        let gross = amount * occurrences;
        let mut ndfl = 0.0;
        let mut fszn = 0.0;
        let mut union = 0.0;
        // Negative payments (fines) are never taxed; untaxed payments are added in full.
        if p.taxed && amount > 0.0 {
            out.taxable_gross += gross;
            if p.tax_ndfl { ndfl = gross * tax.ndfl_rate; }
            if p.tax_fszn { fszn = gross * tax.fszn_rate; }
            if p.tax_union { union = gross * tax.union_rate; }
        }
        out.gross += gross;
        out.ndfl += ndfl;
        out.fszn += fszn;
        out.union += union;
        out.tax += ndfl + fszn + union;
        out.net += gross - ndfl - fszn - union;
    }
    out
}

#[cfg(test)]
fn compute_payments(
    md: &MonthData, days: &[DayInfo], days_in_month: u8, tax: &TaxSettings,
) -> PaymentsBreakdown {
    compute_payments_with_precision(md, days, days_in_month, tax, Precision::TenThousandths)
}

/// Gross needed to hit the saved take-home hourly target under the same
/// hours-only formula that defines `Stats::net_hourly_rate`.
///
/// The flat factor deliberately mirrors the displayed hourly-rate definition:
/// deductions, children and progressive NDFL still affect the full monthly NET,
/// but are not part of this inverse. Returns `None` when the target cannot be
/// reached (no paid hours, 100%+ withholding, or a non-finite result).
#[derive(Clone, Copy, Default)]
struct DecimalPayments {
    gross: Decimal,
    taxable_gross: Decimal,
    tax: Decimal,
    net: Decimal,
}

#[derive(Clone, Copy, Default)]
struct DecimalTaxes {
    ndfl: Decimal,
    fszen: Decimal,
    union: Decimal,
    deduction: Decimal,
}

fn max_zero(value: Decimal) -> Decimal {
    if value > Decimal::ZERO { value } else { Decimal::ZERO }
}

fn decimal_payments(
    md: &MonthData, days: &[DayInfo], days_in_month: u8, tax: &TaxSettings,
    precision: Precision,
) -> DecimalPayments {
    let mut out = DecimalPayments::default();
    for payment in &md.payments {
        if !payment.enabled { continue; }
        let amount = round_decimal(decimal_signed_or_zero(&payment.amount), precision);
        if amount.is_zero() { continue; }
        let occurrences = payment_occurrences(payment, days, days_in_month);
        if occurrences == 0 { continue; }
        let gross = amount * Decimal::from(occurrences);
        let mut withheld = Decimal::ZERO;
        if payment.taxed && amount > Decimal::ZERO {
            out.taxable_gross += gross;
            if payment.tax_ndfl { withheld += gross * decimal_from_f64(tax.ndfl_rate); }
            if payment.tax_fszn { withheld += gross * decimal_from_f64(tax.fszn_rate); }
            if payment.tax_union { withheld += gross * decimal_from_f64(tax.union_rate); }
        }
        out.gross += gross;
        out.tax += withheld;
        out.net += gross - withheld;
    }
    out
}

fn decimal_salary_factor(tax: &TaxSettings) -> Decimal {
    let mut withheld = Decimal::ZERO;
    if tax.ndfl_enabled { withheld += decimal_from_f64(tax.ndfl_rate); }
    if tax.fszn_enabled { withheld += decimal_from_f64(tax.fszn_rate); }
    if tax.union_enabled { withheld += decimal_from_f64(tax.union_rate); }
    let factor = Decimal::ONE - withheld;
    if factor <= Decimal::ZERO { Decimal::ZERO }
    else if factor >= Decimal::ONE { Decimal::ONE }
    else { factor }
}

fn decimal_taxes(gross: Decimal, tax: &TaxSettings) -> DecimalTaxes {
    let base_value = decimal_from_f64(tax.base_value);
    let mut deduction = Decimal::ZERO;
    if tax.ndfl_enabled && tax.std_deduction {
        let limit = base_value * decimal_from_f64(31.35);
        if gross <= limit { deduction += base_value * decimal_from_f64(4.8); }
    }
    deduction += Decimal::from(tax.children) * decimal_from_f64(tax.child_deduction);

    let ndfl = if tax.ndfl_enabled {
        let taxable = max_zero(gross - deduction);
        let ndfl_rate = decimal_from_f64(tax.ndfl_rate);
        let threshold = decimal_from_f64(tax.ndfl_prog_threshold);
        if tax.ndfl_progressive && taxable > threshold {
            threshold * ndfl_rate + (taxable - threshold) * decimal_from_f64(tax.ndfl_prog_rate)
        } else {
            taxable * ndfl_rate
        }
    } else { Decimal::ZERO };
    let fszen = if tax.fszn_enabled { gross * decimal_from_f64(tax.fszn_rate) } else { Decimal::ZERO };
    let union = if tax.union_enabled { gross * decimal_from_f64(tax.union_rate) } else { Decimal::ZERO };
    DecimalTaxes { ndfl, fszen, union, deduction }
}

fn decimal_hours(days: &[DayInfo], precision: Precision, overtime: bool) -> Decimal {
    let raw = days.iter().fold(Decimal::ZERO, |sum, day| {
        sum + decimal_from_f64(if overtime { day.overtime_hours } else { day.work_hours })
    });
    round_decimal(raw, precision)
}

fn decimal_accounted_hours(md: &MonthData, actual: Decimal, average_hours: f64) -> Decimal {
    match md.hours_basis {
        HoursBasis::Actual => actual,
        HoursBasis::Average => {
            if average_hours.is_finite() && average_hours > 0.0 {
                decimal_from_f64(average_hours)
            } else {
                Decimal::ZERO
            }
        }
    }
}

/// Gross needed to hit the saved take-home hourly target under the same
/// hours-only formula that defines `Stats::net_hourly_rate`. All guard
/// arithmetic is Decimal; the released gross is rounded exactly once.
pub fn derive_gross_for_hourly_target(
    md: &MonthData, month: Month, year: i32,
    schedule: &WorkSchedule, tax: &TaxSettings, average_month_hours: f64,
    precision: Precision, custom_holidays: &[CustomHoliday],
) -> Option<Decimal> {
    if effective_manual_overtime_rate(md, precision).is_some() {
        return None;
    }
    let raw_target = md.net_hourly_target?;
    if !raw_target.is_finite() || raw_target <= 0.0 {
        return None;
    }
    let target = round_decimal(decimal_from_f64(raw_target), precision);
    if target <= Decimal::ZERO { return None; }
    let days = month_days_with_custom(md, month, year, schedule, custom_holidays);
    let actual_working_hours = decimal_hours(&days, precision, false);
    let overtime_hours = decimal_hours(&days, precision, true);
    let working_hours = decimal_accounted_hours(md, actual_working_hours, average_month_hours);
    let overtime_rate = decimal_from_f64(md.overtime_preset.value(md.overtime_custom));
    let weighted_hours = working_hours + overtime_hours * overtime_rate;
    if weighted_hours <= Decimal::ZERO { return None; }
    let factor = decimal_salary_factor(tax);
    if factor <= Decimal::ZERO { return None; }
    let payments = decimal_payments(md, &days, month.days_in_month(year), tax, precision);
    let base_salary = round_decimal(decimal_unsigned_or_zero(&md.base_salary), precision);
    let gross = base_salary + (target * weighted_hours + payments.net) / factor;
    if gross > Decimal::ZERO {
        let released = round_decimal(gross, precision);
        (released > Decimal::ZERO).then_some(released)
    } else {
        None
    }
}

/// The user's own gross overtime rate normalized to the selected precision.
/// Empty, invalid and values rounding to zero all mean "not set".
fn manual_overtime_rate(md: &MonthData, precision: Precision) -> Option<Decimal> {
    let rate = round_decimal(decimal_unsigned_or_zero(&md.overtime_gross_rate), precision);
    (rate > Decimal::ZERO).then_some(rate)
}

/// A stored manual rate only drives the calculation while automatic linking
/// to the regular GROSS hourly rate is off. Linking never deletes the manual
/// text; it merely pauses it.
fn effective_manual_overtime_rate(md: &MonthData, precision: Precision) -> Option<Decimal> {
    if md.link_own_rate_to_hourly {
        None
    } else {
        manual_overtime_rate(md, precision)
    }
}

pub fn compute(state: &AppState) -> Stats {
    let empty = MonthData::new_month();
    let md = state.current_ref().unwrap_or(&empty);
    let average = resolve_average_norm_with_custom(
        state.current_year,
        &state.months,
        &state.schedule,
        &state.average_norms,
        state.precision,
        &state.custom_holidays,
    );
    compute_for_precision_with_custom(
        md,
        state.current_month,
        state.current_year,
        &state.schedule,
        &state.tax,
        average.monthly_hours,
        state.precision,
        &state.custom_holidays,
    )
}

pub fn compute_for_precision(
    md: &MonthData, month: Month, year: i32,
    schedule: &WorkSchedule, tax: &TaxSettings, average_month_hours: f64,
    precision: Precision,
) -> Stats {
    compute_for_precision_with_custom(md, month, year, schedule, tax, average_month_hours, precision, &[])
}

#[allow(clippy::too_many_arguments)]
pub fn compute_for_precision_with_custom(
    md: &MonthData, month: Month, year: i32,
    schedule: &WorkSchedule, tax: &TaxSettings, average_month_hours: f64,
    precision: Precision, custom_holidays: &[CustomHoliday],
) -> Stats {
    let rounded = |value: Decimal| round_decimal(value, precision);
    let released = |value: Decimal| decimal_to_f64(rounded(value));
    let base_salary = rounded(decimal_unsigned_or_zero(&md.base_salary));
    let manual_gross = rounded(decimal_unsigned_or_zero(&md.gross_salary));
    let custom_rate = effective_manual_overtime_rate(md, precision);
    let target_active = md.net_hourly_target.is_some() && custom_rate.is_none();
    let manual_total_entered = !md.gross_salary.trim().is_empty();
    let income_mode = if target_active {
        IncomeMode::HourlyTarget
    } else if manual_total_entered {
        IncomeMode::ManualGross
    } else {
        IncomeMode::BaseAccrual
    };
    let linked = md.link_own_rate_to_hourly;
    let days = month_days_with_custom(md, month, year, schedule, custom_holidays);
    let working_days = days.iter().filter(|day| day.work_hours > 0.0).count() as u32;
    let actual_hours = decimal_hours(&days, precision, false);
    let working_hours = decimal_accounted_hours(md, actual_hours, average_month_hours);
    let overtime_hours = decimal_hours(&days, precision, true);
    let overtime_rate = md.overtime_preset.value(md.overtime_custom);
    let overtime_rate_decimal = decimal_from_f64(overtime_rate);
    let total_hours = rounded(working_hours + overtime_hours);
    let weighted_hours = working_hours + overtime_hours * overtime_rate_decimal;
    let payments_for_total = if income_mode == IncomeMode::BaseAccrual {
        decimal_payments(md, &days, month.days_in_month(year), tax, precision)
    } else {
        DecimalPayments::default()
    };
    // Linked rates are derived from guard-digit Decimal arithmetic and are
    // never written back into the manual input. HourlyTarget keeps its
    // existing weighted derivation and only mirrors its regular gross rate.
    let linked_rate_raw = if linked {
        match income_mode {
            IncomeMode::BaseAccrual if working_hours > Decimal::ZERO => {
                Some((base_salary / working_hours).max(Decimal::ZERO))
            }
            IncomeMode::ManualGross if working_hours > Decimal::ZERO && weighted_hours > Decimal::ZERO => {
                let payments_gross = decimal_payments(
                    md, &days, month.days_in_month(year), tax, precision,
                ).gross;
                Some(max_zero(manual_gross - payments_gross) / weighted_hours)
            }
            _ => None,
        }
    } else {
        None
    };
    let manual_overtime_raw = match (custom_rate, linked_rate_raw) {
        (_, Some(rate)) => overtime_hours * rate * overtime_rate_decimal,
        (Some(rate), None) => overtime_hours * rate * overtime_rate_decimal,
        (None, None) => Decimal::ZERO,
    };
    let manual_overtime_gross = rounded(manual_overtime_raw);
    let derived_gross = if income_mode == IncomeMode::HourlyTarget {
        derive_gross_for_hourly_target(
            md, month, year, schedule, tax, average_month_hours, precision, custom_holidays,
        )
    } else {
        None
    };
    let gross_derived = derived_gross.is_some();
    let gross_decimal = match income_mode {
        IncomeMode::HourlyTarget => match derived_gross {
            Some(value) => value,
            None => Decimal::ZERO,
        },
        IncomeMode::ManualGross => manual_gross,
        IncomeMode::BaseAccrual => rounded(max_zero(
            base_salary + manual_overtime_gross + payments_for_total.gross,
        )),
    };
    let has_gross = gross_decimal > Decimal::ZERO;
    let payments = if has_gross {
        decimal_payments(md, &days, month.days_in_month(year), tax, precision)
    } else {
        DecimalPayments::default()
    };
    let salary_part = if income_mode == IncomeMode::BaseAccrual {
        base_salary + manual_overtime_gross
    } else {
        max_zero(gross_decimal - payments.gross)
    };
    let tr = if has_gross { decimal_taxes(salary_part, tax) } else { DecimalTaxes::default() };

    let salary_factor = decimal_salary_factor(tax);
    let overtime_rate_source = if linked {
        OvertimeRateSource::LinkedToHourly
    } else {
        match income_mode {
            IncomeMode::BaseAccrual if custom_rate.is_some() => OvertimeRateSource::ManualGrossRate,
            IncomeMode::BaseAccrual => OvertimeRateSource::Unpaid,
            IncomeMode::ManualGross if custom_rate.is_some() => OvertimeRateSource::ManualGrossRate,
            _ => OvertimeRateSource::DerivedShare,
        }
    };
    let component_mode = income_mode == IncomeMode::BaseAccrual
        || (income_mode == IncomeMode::ManualGross && (custom_rate.is_some() || linked));
    let (
        gross_rate_raw, net_rate_raw, working_pay_raw, hours_gross_pool, hours_net_pool_value,
        overtime_gross_raw, overtime_net_raw,
    ) = if component_mode {
        let regular_pool = if income_mode == IncomeMode::BaseAccrual {
            base_salary
        } else if let Some(rate) = linked_rate_raw {
            rate * working_hours
        } else {
            max_zero(gross_decimal - payments.gross - manual_overtime_gross)
        };
        let (gross_rate, net_rate) = if working_hours > Decimal::ZERO {
            (regular_pool / working_hours, regular_pool * salary_factor / working_hours)
        } else {
            (Decimal::ZERO, Decimal::ZERO)
        };
        (
            gross_rate,
            net_rate,
            regular_pool,
            regular_pool,
            regular_pool * salary_factor,
            manual_overtime_raw,
            manual_overtime_raw * salary_factor,
        )
    } else {
        let gross_hours_pool = max_zero(gross_decimal - base_salary - payments.gross);
        let hours_net_pool = max_zero((gross_decimal - base_salary) * salary_factor - payments.net);
        if weighted_hours > Decimal::ZERO {
            let gross_rate = gross_hours_pool / weighted_hours;
            let net_rate = hours_net_pool / weighted_hours;
            (
                gross_rate,
                net_rate,
                gross_hours_pool * working_hours / weighted_hours,
                gross_hours_pool,
                hours_net_pool,
                gross_rate * overtime_hours * overtime_rate_decimal,
                net_rate * overtime_hours * overtime_rate_decimal,
            )
        } else {
            (
                Decimal::ZERO, Decimal::ZERO, Decimal::ZERO, gross_hours_pool, hours_net_pool,
                Decimal::ZERO, Decimal::ZERO,
            )
        }
    };

    let net_hourly_rate = released(net_rate_raw);
    let gross_hourly_rate = released(gross_rate_raw);
    let working_hours_pay = released(working_pay_raw);
    let overtime_pay = released(overtime_gross_raw);
    let net_overtime_pay = released(overtime_net_raw);
    let ndfl = rounded(tr.ndfl);
    let fszen = rounded(tr.fszen);
    let union = rounded(tr.union);
    let payments_tax = rounded(payments.tax);
    let deduction = rounded(tr.deduction);
    let net_decimal = if has_gross {
        rounded(gross_decimal - ndfl - fszen - union - payments_tax)
    } else {
        Decimal::ZERO
    };

    Stats {
        gross: decimal_to_f64(gross_decimal),
        gross_derived,
        income_mode,
        overtime_rate_source,
        working_days,
        working_hours: decimal_to_f64(working_hours),
        actual_working_hours: decimal_to_f64(actual_hours),
        overtime_hours: decimal_to_f64(overtime_hours),
        overtime_rate,
        overtime_pay,
        total_hours: decimal_to_f64(total_hours),
        net: decimal_to_f64(net_decimal),
        ndfl: decimal_to_f64(ndfl),
        fszen: decimal_to_f64(fszen),
        union: decimal_to_f64(union),
        deduction: decimal_to_f64(deduction),
        working_hours_pay,
        gross_hours_pool: released(hours_gross_pool),
        hours_net_pool: released(hours_net_pool_value),
        net_hourly_rate,
        gross_hourly_rate,
        net_overtime_pay,
        payments_gross: released(payments.gross),
        payments_tax: decimal_to_f64(payments_tax),
        payments_taxable_gross: released(payments.taxable_gross),
        payments_net: released(payments.net),
    }
}

#[cfg(test)]
pub fn compute_for(
    md: &MonthData, month: Month, year: i32,
    schedule: &WorkSchedule, tax: &TaxSettings, average_month_hours: f64,
) -> Stats {
    compute_for_precision(
        md, month, year, schedule, tax, average_month_hours, Precision::TenThousandths,
    )
}

#[cfg(test)]
#[allow(dead_code)]
struct TaxResult { net: f64, ndfl: f64, fszen: f64, union: f64, deduction: f64 }

#[cfg(test)]
fn apply_taxes(gross: f64, t: &TaxSettings) -> TaxResult {
    let mut net = gross;
    let mut deduction = 0.0;

    if t.ndfl_enabled && t.std_deduction && gross <= t.base_value * 31.35 {
        deduction += t.base_value * 4.8;
    }
    deduction += t.children as f64 * t.child_deduction;

    let ndfl = if t.ndfl_enabled {
        let taxable = (gross - deduction).max(0.0);
        let base = if t.ndfl_progressive && taxable > t.ndfl_prog_threshold {
            t.ndfl_prog_threshold * t.ndfl_rate
                + (taxable - t.ndfl_prog_threshold) * t.ndfl_prog_rate
        } else {
            taxable * t.ndfl_rate
        };
        net -= base; base
    } else { 0.0 };

    let fszen = if t.fszn_enabled { let v = gross * t.fszn_rate; net -= v; v } else { 0.0 };
    let union = if t.union_enabled { let v = gross * t.union_rate; net -= v; v } else { 0.0 };

    TaxResult { net, ndfl, fszen, union, deduction }
}

/// Apply manual OVERTIME HOURS input to the monthly timesheet.
///
/// Increase: add the difference from the beginning of the month over working days of the
/// timesheet (Mon-Fri, not a holiday, non-zero working hours), at most the calendar-day limit.
/// Decrease: subtract the difference from the last day of the month that has overtime hours;
/// working hours are never touched.
pub fn set_manual_overtime_with_precision(
    md: &mut MonthData, month: Month, year: i32, schedule: &WorkSchedule, target: f64,
    precision: Precision,
) {
    set_manual_overtime_with_custom(md, month, year, schedule, target, precision, &[])
}

#[allow(clippy::too_many_arguments)]
pub fn set_manual_overtime_with_custom(
    md: &mut MonthData, month: Month, year: i32, schedule: &WorkSchedule, target: f64,
    precision: Precision, custom_holidays: &[CustomHoliday],
) {
    let round = |value: f64| crate::precision::round_f64(value, precision);
    let unit = 10_f64.powi(-(precision.decimals() as i32));
    let target = if target.is_finite() { round(target.max(0.0)) } else { 0.0 };
    let days_in_month = month.days_in_month(year);
    for (day, entry) in md.days.iter_mut() {
        if *day < 1 || *day > days_in_month {
            continue;
        }
        let limit = overtime_day_limit(year, month, *day);
        entry.overtime_hours = if entry.overtime_hours.is_finite() {
            round(entry.overtime_hours.max(0.0).min(limit))
        } else {
            0.0
        };
    }
    let current: f64 = md.days.iter()
        .filter(|(day, _)| **day >= 1 && **day <= days_in_month)
        .map(|(_, entry)| entry.overtime_hours.max(0.0))
        .sum();
    let current = round(current);
    if (target - current).abs() < unit * 0.49 { return; }

    if target > current {
        let mut remaining = round(target - current);
        for day in 1..=days_in_month {
            if remaining <= 0.0 { break; }
            let info = make_day_info_with_custom(md, month, year, schedule, day, custom_holidays);
            if !info.is_working() { continue; }
            let limit = overtime_day_limit(year, month, day);
            let existing = md.days.get(&day).map(|e| e.overtime_hours.max(0.0)).unwrap_or(0.0).min(limit);
            let room = round((limit - existing).max(0.0));
            if room <= 0.0 { continue; }
            let add = remaining.min(room);
            let new_value = round(existing + add);
            md.days.entry(day).or_insert_with(DayEntry::default).overtime_hours = new_value;
            remaining = round(remaining - add);
        }
    } else {
        let mut remaining = round(current - target);
        for day in (1..=days_in_month).rev() {
            if remaining <= 0.0 { break; }
            let existing = md.days.get(&day).map(|e| e.overtime_hours.max(0.0)).unwrap_or(0.0);
            if existing <= 0.0 { continue; }
            let take = remaining.min(existing);
            let new_value = round((existing - take).max(0.0));
            if let Some(entry) = md.days.get_mut(&day) {
                entry.overtime_hours = new_value;
            }
            remaining = round(remaining - take);
        }
    }
}

#[cfg(test)]
pub fn set_manual_overtime(
    md: &mut MonthData, month: Month, year: i32, schedule: &WorkSchedule, target: f64,
) {
    set_manual_overtime_with_precision(md, month, year, schedule, target, Precision::TenThousandths);
}

/// Normalize stored overtime to the calendar-day limits without touching regular
/// hours. Returns true when at least one persisted value had to be limited.
pub fn clamp_overtime(md: &mut MonthData, month: Month, year: i32) -> bool {
    let last = month.days_in_month(year);
    let mut changed = false;
    for (day, entry) in md.days.iter_mut() {
        if *day < 1 || *day > last {
            continue;
        }
        let limit = overtime_day_limit(year, month, *day);
        let normalized = if entry.overtime_hours.is_finite() {
            entry.overtime_hours.max(0.0).min(limit)
        } else {
            0.0
        };
        if normalized != entry.overtime_hours {
            entry.overtime_hours = normalized;
            changed = true;
        }
    }
    changed
}

/// Read-only check used before writing the pre-update backup.
pub fn overtime_needs_clamp(md: &MonthData, month: Month, year: i32) -> bool {
    let last = month.days_in_month(year);
    md.days.iter().any(|(day, entry)| {
        if *day < 1 || *day > last {
            return false;
        }
        let value = entry.overtime_hours;
        !value.is_finite() || value < 0.0 || value > overtime_day_limit(year, month, *day)
    })
}

/// Migrate old saved months: the legacy manually entered OVERTIME HOURS text becomes a
/// monthly timesheet distribution. Idempotent: the legacy string is cleared after migration.
pub fn migrate_state(state: &mut AppState) {
    let precision = state.precision;
    state.average_norms.retain(|_, value| {
        if !value.is_finite() {
            return false;
        }
        let normalized = terminal(*value, precision);
        if (0.01..=744.0).contains(&normalized) {
            *value = normalized;
            true
        } else {
            false
        }
    });
    let schedule = state.schedule;
    let keys: Vec<String> = state.months.keys().cloned().collect();
    for key in keys {
        let (year, month) = AppState::parse_key(&key);
        let Some(md) = state.months.get_mut(&key) else { continue; };
        clamp_overtime(md, month, year);
        if let Some(target) = md.net_hourly_target {
            let rounded = terminal(target, precision);
            md.net_hourly_target = (target.is_finite() && rounded > 0.0).then_some(rounded);
        }
        let has_timesheet_overtime = md.days.values().any(|d| d.overtime_hours > 0.0);
        if !has_timesheet_overtime && !md.overtime_hours.trim().is_empty() {
            let target = parse_money(&md.overtime_hours);
            if target > 0.0 {
                set_manual_overtime_with_precision(md, month, year, &schedule, target, precision);
            }
            md.overtime_hours.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{OvertimeRatePreset, Payment, PaymentFrequency, TaxSettings, WorkSchedule, DayEntry};
    use std::collections::BTreeSet;

    #[test] fn fmt_1500() { assert_eq!(fmt_byr(1548.0), "1 548,00"); }
    #[test] fn fmt_neg()  { assert_eq!(fmt_byr(-18.0), "−18,00"); }
    #[test] fn parse_inputs() {
        assert_eq!(parse_money("1 500,00"), 1500.0);
        assert_eq!(parse_money("10."), 10.0);
        assert_eq!(parse_money(""), 0.0);
    }
    #[test] fn parse_signed_inputs() {
        assert_eq!(parse_signed_money("-100"), -100.0);
        assert_eq!(parse_signed_money("−100,50"), -100.5);
        assert_eq!(parse_signed_money("1 500,00"), 1500.0);
        assert_eq!(parse_signed_money(""), 0.0);
        assert_eq!(parse_signed_money("-"), 0.0);
    }
    #[test] fn fmt_hours_values() {
        assert_eq!(fmt_hours(0.0), "0");
        assert_eq!(fmt_hours(7.5), "7.5");
        assert_eq!(fmt_hours(12.0), "12");
        assert_eq!(fmt_hours(1.25), "1.25");
        assert_eq!(fmt_hours(100.0), "100");
    }
    #[test] fn taxes_1500() {
        let r = apply_taxes(1500.0, &TaxSettings::default());
        assert!((r.fszen - 15.0).abs() < 0.001);
        assert!((r.ndfl  - 195.0).abs() < 0.001);
        assert!((r.net   - 1290.0).abs() < 0.001);
    }

    #[test]
    fn default_timesheet_matches_planned_norm() {
        let schedule = WorkSchedule::default();
        let md = MonthData::new_default();
        let days = month_days(&md, Month::December, 2026, &schedule);
        let sum: f64 = days.iter().map(|d| d.work_hours).sum();
        // December 2026 has 23 weekdays; Catholic Christmas removes one 8-hour day.
        assert!((sum - 176.0).abs() < 0.001);
        // 25 December 2026 is Catholic Christmas (Friday) and must be a day off.
        let xmas = days.iter().find(|d| d.day == 25).unwrap();
        assert!(xmas.holiday);
        assert!(!xmas.is_working());
        // 1 December 2026 is a Tuesday working day with schedule hours.
        let first = days.iter().find(|d| d.day == 1).unwrap();
        assert!(first.is_working());
    }

    #[test]
    fn zero_working_hours_on_weekday_makes_it_a_day_off() {
        let schedule = WorkSchedule::default();
        let mut md = MonthData::new_default();
        md.base_salary = "880".into();
        let before = compute_for(&md, Month::December, 2026, &schedule, &TaxSettings::default(), 0.0);
        md.days.insert(1, DayEntry { work_hours: Some(0.0), overtime_hours: 0.0 });
        let after = compute_for(&md, Month::December, 2026, &schedule, &TaxSettings::default(), 0.0);
        assert_eq!(after.working_days, before.working_days - 1);
        assert!((before.working_hours - after.working_hours - 8.0).abs() < 0.001);
        let days = month_days(&md, Month::December, 2026, &schedule);
        let day1 = days.iter().find(|d| d.day == 1).unwrap();
        assert!(!day1.is_working());
        assert!(day1.is_weekend_for_periodicity());
    }

    fn sample_month_with_payments() -> MonthData {
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.overtime_preset = OvertimeRatePreset::X2;
        // December 2026 has 176 scheduled hours. Four 8h days reduced to 4h give H=160.
        for day in 1..=4 {
            md.days.insert(day, DayEntry { work_hours: Some(4.0), overtime_hours: 0.0 });
        }
        // Ten overtime hours are valid on Saturday 5 December 2026.
        md.days.insert(5, DayEntry { work_hours: None, overtime_hours: 10.0 });
        md.payments.push(Payment {
            id: "1".into(),
            name: "Bonus".into(),
            amount: "100".into(),
            frequency: PaymentFrequency::Monthly,
            enabled: true,
            taxed: true,
            tax_ndfl: true,
            ..Payment::default()
        });
        md
    }

    fn approx(a: f64, b: f64) {
        // Terminal results are rounded once to the default four decimals.
        assert!((a - b).abs() < 5e-4, "expected {b}, got {a}");
    }

    #[test]
    fn manual_gross_hours_net_rate_and_net_match_agreed_example() {
        let schedule = WorkSchedule::default();
        let mut tax = TaxSettings::default();
        tax.std_deduction = false;
        let md = sample_month_with_payments();
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);

        assert_eq!(s.gross, 1600.0);
        assert_eq!(s.working_hours, 160.0);
        assert_eq!(s.overtime_hours, 10.0);
        assert_eq!(s.total_hours, 170.0);
        approx(s.payments_gross, 100.0);
        approx(s.payments_tax, 13.0);
        approx(s.payments_net, 87.0);
        approx(s.ndfl, 195.0);
        approx(s.fszen, 15.0);
        approx(s.net, 1377.0);
        approx(s.gross_hours_pool, 500.0);
        approx(s.hours_net_pool, 429.0);
        approx(s.net_hourly_rate, 429.0 / 180.0);
        approx(s.overtime_pay, 500.0 * 20.0 / 180.0);
        approx(s.working_hours_pay, 500.0 * 160.0 / 180.0);
        approx(s.working_hours_pay + s.overtime_pay, s.gross_hours_pool);
        // The hourly rate excludes Base and Other payments; it is not full NET / hours.
        assert!((s.net / s.total_hours - 1377.0 / 170.0).abs() < 1e-8);
        assert!((s.net_hourly_rate - s.net / s.total_hours).abs() > 5.0);
    }

    #[test]
    fn legacy_gross_is_ignored_and_manual_gross_drives_stats() {
        let schedule = WorkSchedule::default();
        let mut tax = TaxSettings::default();
        tax.std_deduction = false;
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.gross = "9999".into();
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(s.gross, 1600.0);
        approx(s.net, 1600.0 - 208.0 - 16.0);
        approx(s.hours_net_pool, 600.0 * 0.86);
        approx(s.net_hourly_rate, 600.0 * 0.86 / 176.0);

        md.gross_salary.clear();
        let empty = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(empty.gross, 1000.0);
        assert_eq!(empty.income_mode, IncomeMode::BaseAccrual);
        approx(empty.ndfl, 130.0);
        approx(empty.net, 1000.0 - empty.ndfl - 10.0);
        approx(empty.net_hourly_rate, 1000.0 * 0.86 / 176.0);
        assert_eq!(empty.overtime_pay, 0.0);
    }

    #[test]
    fn missing_or_zero_gross_does_not_apply_stored_payments() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.payments.push(Payment {
            id: "bonus".into(),
            amount: "100".into(),
            frequency: PaymentFrequency::Monthly,
            enabled: true,
            taxed: true,
            tax_ndfl: true,
            ..Payment::default()
        });
        md.payments.push(Payment {
            id: "fine".into(),
            amount: "-50".into(),
            frequency: PaymentFrequency::Monthly,
            enabled: true,
            ..Payment::default()
        });

        for blank_gross in ["", "  "] {
            md.gross_salary = blank_gross.into();
            let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
            assert_eq!(s.income_mode, IncomeMode::BaseAccrual);
            assert_eq!(s.gross, 1050.0, "input {blank_gross:?}");
            approx(s.payments_gross, 50.0);
            approx(s.payments_net, 37.0);
            approx(s.payments_tax, 13.0);
            assert!(s.net > 0.0);
        }
        for explicit_zero in ["0", "."] {
            md.gross_salary = explicit_zero.into();
            let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
            assert_eq!(s.income_mode, IncomeMode::ManualGross);
            assert_eq!(s.gross, 0.0, "input {explicit_zero:?}");
            assert_eq!(s.net, 0.0, "input {explicit_zero:?}");
            assert_eq!(s.ndfl, 0.0, "input {explicit_zero:?}");
            assert_eq!(s.payments_gross, 0.0, "input {explicit_zero:?}");
        }
    }

    #[test]
    fn flat_hourly_factor_ignores_deductions_children_and_progressive_rate_but_net_uses_them() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings {
            ndfl_enabled: true,
            ndfl_rate: 0.13,
            ndfl_progressive: true,
            ndfl_prog_threshold: 500.0,
            ndfl_prog_rate: 0.30,
            fszn_enabled: true,
            fszn_rate: 0.01,
            union_enabled: true,
            union_rate: 0.02,
            std_deduction: true,
            base_value: 37.0,
            children: 2,
            child_deduction: 50.0,
        };
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        // Hourly factor: only the selected percentage rates, no deductions/progression.
        approx(s.hours_net_pool, 600.0 * 0.84);
        approx(s.net_hourly_rate, 600.0 * 0.84 / 176.0);
        // Full NET keeps the existing progressive/deduction engine on S = 1600.
        approx(s.deduction, 100.0);
        approx(s.ndfl, 500.0 * 0.13 + 1000.0 * 0.30);
        approx(s.fszen, 16.0);
        approx(s.union, 32.0);
        approx(s.net, 1600.0 - 365.0 - 16.0 - 32.0);
    }

    #[test]
    fn disabled_global_withholdings_are_absent_from_both_hourly_and_net() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings {
            ndfl_enabled: false,
            fszn_enabled: false,
            union_enabled: false,
            ..TaxSettings::default()
        };
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        approx(s.hours_net_pool, 600.0);
        approx(s.net_hourly_rate, 600.0 / 176.0);
        approx(s.net, 1600.0);
        assert_eq!(s.ndfl, 0.0);
        assert_eq!(s.fszen, 0.0);
        assert_eq!(s.union, 0.0);
    }

    #[test]
    fn payments_are_removed_from_hourly_pool_after_their_own_tax_but_stay_in_net() {
        let schedule = WorkSchedule::default();
        let mut tax = TaxSettings::default();
        tax.std_deduction = false;
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        // Untaxed bonus: subtract all 100 from the hourly pool, add all 100 to NET.
        md.payments.push(Payment {
            id: "1".into(),
            amount: "100".into(),
            frequency: PaymentFrequency::Monthly,
            enabled: true,
            taxed: false,
            ..Payment::default()
        });
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        approx(s.payments_gross, 100.0);
        approx(s.payments_tax, 0.0);
        approx(s.hours_net_pool, 600.0 * 0.86 - 100.0);
        approx(s.gross_hours_pool, 500.0);
        approx(s.net, 1290.0 + 100.0);

        // Disabled bonus is inside manually entered G? No: it does not participate at all.
        md.payments[0].enabled = false;
        let disabled = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        approx(disabled.payments_gross, 0.0);
        approx(disabled.hours_net_pool, 600.0 * 0.86);
        approx(disabled.gross_hours_pool, 600.0);
        approx(disabled.net, 1600.0 - 208.0 - 16.0);
    }

    #[test]
    fn fine_is_untaxed_and_removed_from_hourly_rate_but_reduces_total_net() {
        let schedule = WorkSchedule::default();
        let mut tax = TaxSettings::default();
        tax.std_deduction = false;
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1550".into();
        md.payments.push(Payment {
            id: "fine".into(),
            amount: "-50".into(),
            frequency: PaymentFrequency::Monthly,
            enabled: true,
            taxed: true,
            tax_ndfl: true,
            tax_fszn: true,
            tax_union: true,
            ..Payment::default()
        });
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        approx(s.payments_gross, -50.0);
        approx(s.payments_tax, 0.0);
        approx(s.payments_net, -50.0);
        // (1550 - 1000) * 0.86 - (-50) = 473 + 50 = 523.
        approx(s.hours_net_pool, 523.0);
        approx(s.net_hourly_rate, 523.0 / 176.0);
        approx(s.gross_hours_pool, 600.0);
        // Gross includes the fine; salary part before the fine is 1600.
        approx(s.ndfl, 208.0);
        approx(s.fszen, 16.0);
        approx(s.net, 1550.0 - 208.0 - 16.0);
    }

    #[test]
    fn negative_hours_pool_is_clamped_and_never_produces_negative_rates_or_overtime_pay() {
        let schedule = WorkSchedule::default();
        let mut tax = TaxSettings::default();
        tax.std_deduction = false;
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "500".into();
        md.overtime_preset = OvertimeRatePreset::X2;
        md.days.insert(1, DayEntry { work_hours: Some(4.0), overtime_hours: 5.0 });
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(s.gross_hours_pool, 0.0);
        assert_eq!(s.hours_net_pool, 0.0);
        assert_eq!(s.net_hourly_rate, 0.0);
        assert_eq!(s.overtime_pay, 0.0);
        approx(s.net, 500.0 * 0.86);

        // Payments can also consume the whole residual after taxes.
        let mut md2 = MonthData::new_default();
        md2.base_salary = "1100".into();
        md2.gross_salary = "1300".into();
        md2.days.insert(1, DayEntry { work_hours: Some(4.0), overtime_hours: 5.0 });
        md2.overtime_preset = OvertimeRatePreset::X2;
        md2.payments.push(Payment {
            id: "1".into(),
            amount: "250".into(),
            frequency: PaymentFrequency::Monthly,
            enabled: true,
            taxed: false,
            ..Payment::default()
        });
        let s2 = compute_for(&md2, Month::December, 2026, &schedule, &tax, 0.0);
        approx(s2.hours_net_pool, 0.0);
        approx(s2.gross_hours_pool, 0.0);
        assert_eq!(s2.net_hourly_rate, 0.0);
        assert_eq!(s2.overtime_pay, 0.0);
        assert!(s2.net > 0.0);
    }

    #[test]
    fn zero_effective_hours_or_zero_multiplier_produce_zero_rates_without_nan() {
        let schedule = WorkSchedule { hours: [0.0; 7] };
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(s.total_hours, 0.0);
        assert!(s.net_hourly_rate.is_finite());
        assert_eq!(s.net_hourly_rate, 0.0);
        assert_eq!(s.overtime_pay, 0.0);
        assert_eq!(s.working_hours_pay, 0.0);

        md.days.insert(5, DayEntry { work_hours: Some(0.0), overtime_hours: 5.0 });
        md.overtime_preset = OvertimeRatePreset::Custom;
        md.overtime_custom = 0.0;
        let zero_coefficient = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(zero_coefficient.total_hours, 5.0);
        assert_eq!(zero_coefficient.net_hourly_rate, 0.0);
        assert_eq!(zero_coefficient.overtime_pay, 0.0);
        assert!(zero_coefficient.net.is_finite());
    }

    #[test]
    fn overtime_multiplier_changes_weighted_rate_and_reference_pay_not_entered_gross_or_net() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.days.insert(5, DayEntry { work_hours: None, overtime_hours: 10.0 });
        md.overtime_preset = OvertimeRatePreset::X1;
        let x1 = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        md.overtime_preset = OvertimeRatePreset::X2;
        let x2 = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(x1.gross, x2.gross);
        approx(x1.net, x2.net);
        approx(x1.hours_net_pool, 516.0);
        approx(x2.hours_net_pool, 516.0);
        approx(x1.net_hourly_rate, 516.0 / 186.0);
        approx(x2.net_hourly_rate, 516.0 / 196.0);
        approx(x1.overtime_pay, 600.0 * 10.0 / 186.0);
        approx(x2.overtime_pay, 600.0 * 20.0 / 196.0);
    }

    #[test]
    fn recurring_payments_use_timesheet_frequency_in_both_pools() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "3000".into();
        md.payments.push(Payment {
            id: "daily".into(),
            amount: "10".into(),
            frequency: PaymentFrequency::Weekdays,
            enabled: true,
            taxed: true,
            tax_ndfl: true,
            ..Payment::default()
        });
        let days = month_days(&md, Month::December, 2026, &schedule);
        let occurrences = days.iter().filter(|d| d.is_working()).count() as f64;
        let p_gross = 10.0 * occurrences;
        let p_net = p_gross * 0.87;
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        approx(s.payments_gross, p_gross);
        approx(s.payments_net, p_net);
        approx(s.gross_hours_pool, 3000.0 - 1000.0 - p_gross);
        approx(s.hours_net_pool, 2000.0 * 0.86 - p_net);
        approx(s.net_hourly_rate, s.hours_net_pool / 176.0);
    }

    #[test]
    fn manual_overtime_increase_distributes_from_month_start_with_4h_weekday_cap() {
        let schedule = WorkSchedule::default();
        // March 2027 starts on Monday and has no holidays on 1-3 March.
        let mut md = MonthData::new_default();
        set_manual_overtime(&mut md, Month::March, 2027, &schedule, 25.5);
        let days = month_days(&md, Month::March, 2027, &schedule);
        let ot: Vec<f64> = days.iter().map(|d| d.overtime_hours).collect();
        for day in [1usize, 2, 3, 4, 5, 9] {
            assert!((ot[day - 1] - 4.0).abs() < 1e-9, "day {day}: {}", ot[day - 1]);
        }
        assert!((ot[9] - 1.5).abs() < 1e-9, "day 10: {}", ot[9]);
        assert!(ot[5..8].iter().all(|v| *v == 0.0), "weekend and holiday stay empty");
        assert!(ot[10..].iter().all(|v| *v == 0.0));
        // Working hours were not changed.
        let work_sum: f64 = days.iter().map(|d| d.work_hours).sum();
        // March 2027 has 23 weekdays and one holiday (8 March), so 22 * 8 = 176 hours.
        assert!((work_sum - 176.0).abs() < 1e-9);
    }

    #[test]
    fn manual_overtime_skips_weekends_holidays_and_zero_hour_weekdays_and_clamps() {
        let schedule = WorkSchedule::default();
        // January 2027: 1 Jan is a holiday (Friday), 2-3 Jan are Sat/Sun.
        // Zero out Monday 4 January and make Tuesday 5 January have explicit 8h.
        let mut md = MonthData::new_default();
        md.days.insert(4, DayEntry { work_hours: Some(0.0), overtime_hours: 0.0 });
        set_manual_overtime(&mut md, Month::January, 2027, &schedule, 13.0);
        let days = month_days(&md, Month::January, 2027, &schedule);
        let by_day = |n: u8| days.iter().find(|d| d.day == n).unwrap().overtime_hours;
        assert_eq!(by_day(1), 0.0);
        assert_eq!(by_day(2), 0.0);
        assert_eq!(by_day(3), 0.0);
        assert_eq!(by_day(4), 0.0);
        assert_eq!(by_day(5), 4.0);
        assert_eq!(by_day(6), 4.0);
        assert_eq!(by_day(7), 0.0, "7 January is an enabled holiday");
        assert_eq!(by_day(8), 4.0);
        assert_eq!(by_day(11), 1.0);
        // Capacity overflow is clamped: huge target never exceeds 4 per eligible working day.
        let mut md2 = MonthData::new_default();
        set_manual_overtime(&mut md2, Month::January, 2027, &schedule, 500.0);
        let days2 = month_days(&md2, Month::January, 2027, &schedule);
        let eligible = days2.iter().filter(|d| d.is_working()).count() as f64;
        let total: f64 = days2.iter().map(|d| d.overtime_hours).sum();
        assert!((total - eligible * 4.0).abs() < 0.001);
        assert!(days2.iter().all(|d| d.overtime_hours <= 4.0 + 1e-9));
    }

    #[test]
    fn manual_overtime_decrease_takes_only_overtime_from_last_days() {
        let schedule = WorkSchedule::default();
        let mut md = MonthData::new_default();
        // Start with a full norm and explicit overtime on two working days.
        md.days.insert(1, DayEntry { work_hours: None, overtime_hours: 2.0 });
        md.days.insert(2, DayEntry { work_hours: None, overtime_hours: 3.0 });
        md.days.insert(5, DayEntry { work_hours: None, overtime_hours: 4.0 });
        let before_work: Vec<Option<f64>> = month_days(&md, Month::March, 2027, &schedule).iter()
            .map(|d| md.days.get(&d.day).and_then(|e| e.work_hours)).collect();
        set_manual_overtime(&mut md, Month::March, 2027, &schedule, 6.0);
        let days = month_days(&md, Month::March, 2027, &schedule);
        let by_day = |n: u8| days.iter().find(|d| d.day == n).unwrap().overtime_hours;
        // The 5th is the last day with overtime: 4 -> 1 (took 3), 2nd: 3, 1st: 2 => total 6.
        assert!((by_day(5) - 1.0).abs() < 1e-9);
        assert!((by_day(2) - 3.0).abs() < 1e-9);
        assert!((by_day(1) - 2.0).abs() < 1e-9);
        let after_work: Vec<Option<f64>> = days.iter()
            .map(|d| md.days.get(&d.day).and_then(|e| e.work_hours)).collect();
        assert_eq!(before_work, after_work);
        // Removing more than the last day holds continues with the previous day that has overtime.
        set_manual_overtime(&mut md, Month::March, 2027, &schedule, 4.0);
        let days = month_days(&md, Month::March, 2027, &schedule);
        let by_day = |n: u8| days.iter().find(|d| d.day == n).unwrap().overtime_hours;
        assert_eq!(by_day(5), 0.0); // 1 -> 0
        assert_eq!(by_day(2), 2.0); // 3 -> 2 (took 1)
        assert_eq!(by_day(1), 2.0);
        let after_work: Vec<Option<f64>> = days.iter()
            .map(|d| md.days.get(&d.day).and_then(|e| e.work_hours)).collect();
        assert_eq!(before_work, after_work);
        // Decreasing to zero clears every overtime hour.
        set_manual_overtime(&mut md, Month::March, 2027, &schedule, 0.0);
        let days = month_days(&md, Month::March, 2027, &schedule);
        assert!(days.iter().all(|d| d.overtime_hours == 0.0));
        // Negative target behaves like zero.
        set_manual_overtime(&mut md, Month::March, 2027, &schedule, -10.0);
        assert!(month_days(&md, Month::March, 2027, &schedule).iter().all(|d| d.overtime_hours == 0.0));
    }

    fn pay(amount: &str, frequency: PaymentFrequency) -> Payment {
        Payment { amount: amount.into(), frequency, ..Payment::default() }
    }

    #[test]
    fn payment_occurrences_follow_calendar() {
        let schedule = WorkSchedule::default();
        let mut md = MonthData::new_default();
        md.base_salary = "0".into();
        let days = month_days(&md, Month::December, 2026, &schedule);
        let weekdays = days.iter().filter(|d| d.is_working()).count() as u32;
        let weekends = days.iter().filter(|d| d.is_weekend_for_periodicity()).count() as u32;
        assert_eq!(weekdays + weekends, 31);
        assert_eq!(payment_occurrences(&pay("10", PaymentFrequency::Monthly), &days, 31), 1);
        assert_eq!(payment_occurrences(&pay("10", PaymentFrequency::Weekdays), &days, 31), weekdays);
        assert_eq!(payment_occurrences(&pay("10", PaymentFrequency::Weekends), &days, 31), weekends);
        // Zero-hour weekday becomes a weekend for periodicity.
        md.days.insert(1, DayEntry { work_hours: Some(0.0), overtime_hours: 0.0 });
        let days2 = month_days(&md, Month::December, 2026, &schedule);
        assert_eq!(payment_occurrences(&pay("10", PaymentFrequency::Weekdays), &days2, 31), weekdays - 1);
        assert_eq!(payment_occurrences(&pay("10", PaymentFrequency::Weekends), &days2, 31), weekends + 1);
        // Custom days: only unique valid days within the month count.
        let mut custom = pay("10", PaymentFrequency::Custom);
        custom.custom_days = BTreeSet::from([1, 25, 31, 32]);
        assert_eq!(payment_occurrences(&custom, &days, 31), 3);
        // February 2026 has 28 days: day 31 is ignored.
        let days_feb = month_days(&md, Month::February, 2026, &schedule);
        assert_eq!(payment_occurrences(&custom, &days_feb, 28), 2);
    }

    #[test]
    fn payment_taxes_are_flat_selected_rates_and_negative_is_untaxed() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default(); // NDFL 13%, FSZN 1%, union 1% (disabled in global settings)
        let mut md = MonthData::new_default();
        md.payments.push(Payment { id: "1".into(), amount: "100".into(), taxed: true, tax_ndfl: true, tax_fszn: true, tax_union: true, ..Payment::default() });
        let days = month_days(&md, Month::December, 2026, &schedule);
        let b = compute_payments(&md, &days, 31, &tax);
        assert!((b.gross - 100.0).abs() < 1e-9);
        assert!((b.ndfl - 13.0).abs() < 1e-9);
        assert!((b.fszn - 1.0).abs() < 1e-9);
        assert!((b.union - 1.0).abs() < 1e-9);
        assert!((b.net - 85.0).abs() < 1e-9);
        // Untaxed payment is added in full.
        md.payments[0].taxed = false;
        let b = compute_payments(&md, &days, 31, &tax);
        assert!((b.net - 100.0).abs() < 1e-9);
        assert_eq!(b.tax, 0.0);
        // Negative payment is never taxed, even with the taxed flag on.
        md.payments[0].taxed = true;
        md.payments[0].amount = "-100".into();
        let b = compute_payments(&md, &days, 31, &tax);
        assert!((b.gross + 100.0).abs() < 1e-9);
        assert_eq!(b.tax, 0.0);
        assert!((b.net + 100.0).abs() < 1e-9);
        // Disabled payment is ignored.
        md.payments[0].amount = "100".into();
        md.payments[0].enabled = false;
        let b = compute_payments(&md, &days, 31, &tax);
        assert_eq!(b.net, 0.0);
    }

    #[test]
    fn legacy_overtime_text_is_migrated_into_timesheet() {
        let mut state = AppState::default();
        let mut md = MonthData::new_default();
        md.overtime_hours = "25,5".into();
        state.months.insert("2027-03".into(), md);
        migrate_state(&mut state);
        let md = state.months.get("2027-03").unwrap();
        assert!(md.overtime_hours.is_empty());
        let schedule = state.schedule;
        let days = month_days(md, Month::March, 2027, &schedule);
        let total: f64 = days.iter().map(|d| d.overtime_hours).sum();
        assert!((total - 25.5).abs() < 0.001);
        // Idempotent: second migration changes nothing.
        let snapshot = md.clone();
        migrate_state(&mut state);
        assert_eq!(state.months.get("2027-03").unwrap(), &snapshot);
    }

    #[test]
    fn overtime_rate_preset_still_scales_overtime_pay() {
        let schedule = WorkSchedule::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.overtime_preset = OvertimeRatePreset::X2;
        md.days.insert(1, DayEntry { work_hours: None, overtime_hours: 3.0 });
        let s = compute_for(&md, Month::December, 2026, &schedule, &TaxSettings::default(), 0.0);
        assert!((s.overtime_rate - 2.0).abs() < 1e-9);
        approx(s.overtime_pay, 600.0 * 3.0 * 2.0 / (176.0 + 6.0));
    }

    #[test]
    fn hourly_target_derives_gross_and_tracks_hours_and_base() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.net_hourly_target = Some(10.0);

        let first = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert!(first.gross_derived);
        approx(first.net_hourly_rate, 10.0);
        assert!(first.net > 0.0);
        assert!(first.gross > 1000.0);

        // Three overtime hours at the default x1.5 add 4.5 weighted hours.
        md.days.insert(1, DayEntry { work_hours: None, overtime_hours: 3.0 });
        let extra = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert!(extra.gross_derived);
        approx(extra.net_hourly_rate, 10.0);
        approx(extra.gross - first.gross, 10.0 * 3.0 * 1.5 / 0.86);

        // Raising Base raises the required Gross one-for-one while the target stays put.
        md.base_salary = "1200".into();
        let raised = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        approx(raised.net_hourly_rate, 10.0);
        approx(raised.gross - extra.gross, 200.0);
    }

    #[test]
    fn hourly_target_gross_includes_other_payments_after_their_taxes() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.net_hourly_target = Some(10.0);
        md.payments.push(Payment {
            amount: "100".into(), taxed: true, tax_ndfl: true, tax_fszn: true,
            ..Payment::default()
        });
        md.payments.push(Payment {
            amount: "50".into(), taxed: false, ..Payment::default()
        });
        md.payments.push(Payment {
            amount: "-20".into(), taxed: true, tax_ndfl: true, ..Payment::default()
        });
        let days = month_days(&md, Month::December, 2026, &schedule);
        let payments = compute_payments(&md, &days, 31, &tax);
        approx(payments.taxable_gross, 100.0);
        approx(payments.tax, 14.0);
        approx(payments.net, 86.0 + 50.0 - 20.0);
        assert_eq!(fmt_percent(payments.tax / payments.taxable_gross), "14%");

        let stats = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        let expected = 1000.0 + (10.0 * 176.0 + payments.net) / 0.86;
        approx(stats.gross, expected);
        approx(stats.net_hourly_rate, 10.0);
        approx(stats.payments_taxable_gross, 100.0);
    }

    #[test]
    fn resetting_hourly_target_restores_the_untouched_manual_gross() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        let manual = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert!(!manual.gross_derived);
        approx(manual.gross, 1600.0);

        md.net_hourly_target = Some(10.0);
        let targeted = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert!(targeted.gross_derived);
        assert!((targeted.gross - 1600.0).abs() > 1.0);
        assert_eq!(md.gross_salary, "1600");

        md.net_hourly_target = None;
        let restored = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert!(!restored.gross_derived);
        approx(restored.gross, 1600.0);
        approx(restored.net, manual.net);
        assert_eq!(md.gross_salary, "1600");
    }

    #[test]
    fn inactive_hourly_target_never_falls_back_to_manual_gross() {
        let schedule = WorkSchedule::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.net_hourly_target = Some(10.0);

        let zero_schedule = WorkSchedule { hours: [0.0; 7] };
        let no_hours = compute_for(&md, Month::December, 2026, &zero_schedule, &TaxSettings::default(), 0.0);
        assert!(!no_hours.gross_derived);
        assert_eq!(no_hours.gross, 0.0);
        assert_eq!(no_hours.net, 0.0);
        assert_eq!(no_hours.net_hourly_rate, 0.0);

        let mut all_withheld = TaxSettings::default();
        all_withheld.ndfl_rate = 1.0;
        all_withheld.fszn_enabled = false;
        let impossible = compute_for(&md, Month::December, 2026, &schedule, &all_withheld, 0.0);
        assert!(!impossible.gross_derived);
        assert_eq!(impossible.gross, 0.0);
        assert_eq!(impossible.net, 0.0);

        md.net_hourly_target = None;
        let restored = compute_for(&md, Month::December, 2026, &schedule, &TaxSettings::default(), 0.0);
        approx(restored.gross, 1600.0);
    }

    #[test]
    fn hourly_target_input_and_percentage_formatting_are_bounded() {
        assert_eq!(parse_hourly_target("10"), Some(10.0));
        assert_eq!(parse_hourly_target(" 12,345 "), Some(12.35));
        assert_eq!(parse_hourly_target("0.001"), None);
        for invalid in ["", "0", "-5", "−5", "abc", "1e999"] {
            assert_eq!(parse_hourly_target(invalid), None, "{invalid}");
        }
        assert_eq!(fmt_percent(0.13), "13%");
        assert_eq!(fmt_percent(0.01), "1%");
        assert_eq!(fmt_percent(0.015), "1.5%");
        assert_eq!(fmt_percent(1.0 / 3.0), "33.33%");
        assert_eq!(fmt_percent(f64::NAN), "0%");
    }

    #[test]
    fn monthly_norm_parser_accepts_only_positive_hours_up_to_a_full_month() {
        assert_eq!(parse_monthly_norm("168"), Some(168.0));
        assert_eq!(parse_monthly_norm(" 168,25 "), Some(168.25));
        assert_eq!(parse_monthly_norm("167.256"), Some(167.26));
        assert_eq!(parse_monthly_norm("744"), Some(744.0));
        assert_eq!(parse_monthly_norm("0.01"), Some(0.01));
        for invalid in ["", "0", "0.004", "-5", "744.01", "abc", "168h", "1e999"] {
            assert_eq!(parse_monthly_norm(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn automatic_monthly_norm_is_annual_planned_regular_hours_divided_by_twelve() {
        let schedule = WorkSchedule::default();
        let none = BTreeMap::new();
        let months = BTreeMap::new();

        let y2026 = resolve_average_norm(2026, &months, &schedule, &none);
        assert_eq!(y2026.annual_hours, 2032.0);
        assert_eq!(y2026.auto_monthly_hours, 169.3333);
        assert_eq!(y2026.monthly_hours, 169.3333);
        assert_eq!(y2026.source, AverageNormSource::Auto);

        let y2027 = resolve_average_norm(2027, &months, &schedule, &none);
        assert_eq!(y2027.annual_hours, 2056.0);
        assert_eq!(y2027.monthly_hours, 171.3333);

        // A leap year can still land on a whole number of hours per month.
        let y2028 = resolve_average_norm(2028, &months, &schedule, &none);
        assert_eq!(y2028.annual_hours, 2016.0);
        assert_eq!(y2028.monthly_hours, 168.0);
    }

    #[test]
    fn automatic_norm_follows_schedule_and_holiday_choices_but_ignores_timesheet_hours() {
        let mixed = WorkSchedule { hours: [7.25, 7.25, 7.25, 7.25, 7.25, 0.0, 0.0] };
        let none = BTreeMap::new();
        let months = BTreeMap::new();
        // 254 planned weekdays in 2026: 254 * 7.25 / 12 = 153.4583...
        let mixed_norm = resolve_average_norm(2026, &months, &mixed, &none);
        assert_eq!(mixed_norm.annual_hours, 1841.5);
        assert_eq!(mixed_norm.monthly_hours, 153.4583);

        let schedule = WorkSchedule::default();
        let mut january = MonthData::new_default();
        january.holiday_overrides.insert("new_year".into(), false);
        january.days.insert(5, DayEntry { work_hours: Some(1.0), overtime_hours: 9.0 });
        january.days.insert(1, DayEntry { work_hours: Some(8.0), overtime_hours: 0.0 });
        let mut months = BTreeMap::new();
        months.insert(AppState::month_key(2026, Month::January), january);
        let adjusted = resolve_average_norm(2026, &months, &schedule, &none);
        // One enabled holiday restored adds 8 h to the annual total. Explicit
        // timesheet edits, including work on that holiday, do not enter the norm.
        assert_eq!(adjusted.annual_hours, 2040.0);
        assert_eq!(adjusted.monthly_hours, 170.0);
        assert_eq!(resolve_average_norm(2027, &months, &schedule, &none).monthly_hours, 171.3333);
    }

    #[test]
    fn manual_monthly_norm_overrides_only_its_year_and_resets_to_auto() {
        let schedule = WorkSchedule::default();
        let months = BTreeMap::new();
        let mut overrides = BTreeMap::new();
        overrides.insert(2026, 168.256);
        overrides.insert(2027, f64::NAN);
        overrides.insert(2028, -1.0);
        overrides.insert(2029, 0.0);
        overrides.insert(2030, 800.0);

        let fixed = resolve_average_norm(2026, &months, &schedule, &overrides);
        assert_eq!(fixed.annual_hours, 2032.0);
        assert_eq!(fixed.auto_monthly_hours, 169.3333);
        assert_eq!(fixed.monthly_hours, 168.256);
        assert_eq!(fixed.source, AverageNormSource::Custom);

        for year in [2027, 2028, 2029, 2030] {
            let fallback = resolve_average_norm(year, &months, &schedule, &overrides);
            assert_eq!(fallback.source, AverageNormSource::Auto, "{year}");
            assert_eq!(fallback.monthly_hours, fallback.auto_monthly_hours, "{year}");
        }

        overrides.remove(&2026);
        let reset = resolve_average_norm(2026, &months, &schedule, &overrides);
        assert_eq!(reset.source, AverageNormSource::Auto);
        assert_eq!(reset.monthly_hours, 169.3333);
    }

    #[test]
    fn zero_schedule_produces_zero_automatic_norm_without_panicking() {
        let zero = WorkSchedule { hours: [0.0; 7] };
        let norm = resolve_average_norm(2026, &BTreeMap::new(), &zero, &BTreeMap::new());
        assert_eq!(norm.annual_hours, 0.0);
        assert_eq!(norm.auto_monthly_hours, 0.0);
        assert_eq!(norm.monthly_hours, 0.0);
        assert_eq!(norm.source, AverageNormSource::Auto);
    }

    #[test]
    fn average_basis_changes_only_hourly_accounting_for_manual_gross() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let md = sample_month_with_payments();
        let actual = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);

        let mut averaged_month = md.clone();
        averaged_month.hours_basis = HoursBasis::Average;
        let averaged = compute_for(&averaged_month, Month::December, 2026, &schedule, &tax, 168.0);

        // Monthly pay and withholdings depend on the entered Gross, not on the hour basis.
        for (a, b, name) in [
            (actual.gross, averaged.gross, "gross"),
            (actual.net, averaged.net, "net"),
            (actual.ndfl, averaged.ndfl, "ndfl"),
            (actual.fszen, averaged.fszen, "fszn"),
            (actual.union, averaged.union, "union"),
            (actual.deduction, averaged.deduction, "deduction"),
            (actual.payments_gross, averaged.payments_gross, "payments gross"),
            (actual.payments_tax, averaged.payments_tax, "payments tax"),
            (actual.payments_net, averaged.payments_net, "payments net"),
            (actual.gross_hours_pool, averaged.gross_hours_pool, "gross hours pool"),
            (actual.hours_net_pool, averaged.hours_net_pool, "hours net pool"),
        ] {
            approx(a, b);
            assert!(a == b || (a - b).abs() < 1e-8, "{name}: {a} vs {b}");
        }
        assert_eq!(actual.working_days, averaged.working_days);
        assert_eq!(actual.actual_working_hours, 160.0);
        assert_eq!(averaged.actual_working_hours, 160.0);
        assert_eq!(actual.overtime_hours, 10.0);
        assert_eq!(averaged.overtime_hours, 10.0);

        // Actual: 160 regular + 10 overtime × 2 = 180 weighted hours.
        assert_eq!(actual.working_hours, 160.0);
        assert_eq!(actual.total_hours, 170.0);
        approx(actual.net_hourly_rate, 429.0 / 180.0);
        approx(actual.overtime_pay, 500.0 * 20.0 / 180.0);

        // Average: the 168 h norm replaces only regular hours; overtime stays
        // actual and still carries its coefficient: 168 + 10 × 2 = 188.
        assert_eq!(averaged.working_hours, 168.0);
        assert_eq!(averaged.total_hours, 178.0);
        approx(averaged.net_hourly_rate, 429.0 / 188.0);
        approx(averaged.overtime_pay, 500.0 * 20.0 / 188.0);
        approx(averaged.working_hours_pay, 500.0 * 168.0 / 188.0);
        approx(averaged.working_hours_pay + averaged.overtime_pay, averaged.gross_hours_pool);
        assert!(averaged.net_hourly_rate < actual.net_hourly_rate);

        // The stored manual amount is untouched and switching back is exact.
        assert_eq!(averaged_month.gross_salary, "1600");
        averaged_month.hours_basis = HoursBasis::Actual;
        let restored = compute_for(&averaged_month, Month::December, 2026, &schedule, &tax, 168.0);
        approx(restored.net_hourly_rate, actual.net_hourly_rate);
        approx(restored.overtime_pay, actual.overtime_pay);
        assert_eq!(restored.total_hours, actual.total_hours);
    }

    #[test]
    fn hourly_target_uses_average_norm_plus_actual_weighted_overtime() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = sample_month_with_payments();
        md.net_hourly_target = Some(15.0);
        let payments = compute_payments(
            &md,
            &month_days(&md, Month::December, 2026, &schedule),
            31,
            &tax,
        );

        md.hours_basis = HoursBasis::Actual;
        let actual = compute_for(&md, Month::December, 2026, &schedule, &tax, 168.0);
        let expected_actual = 1000.0 + (15.0 * 180.0 + payments.net) / 0.86;
        approx(actual.gross, expected_actual);
        approx(actual.net_hourly_rate, 15.0);
        let actual_gross = actual.gross;
        let actual_net = actual.net;

        md.hours_basis = HoursBasis::Average;
        let averaged = compute_for(&md, Month::December, 2026, &schedule, &tax, 168.0);
        let expected_average = 1000.0 + (15.0 * 188.0 + payments.net) / 0.86;
        approx(averaged.gross, expected_average);
        approx(averaged.net_hourly_rate, 15.0);
        approx(averaged.gross - actual_gross, 15.0 * 8.0 / 0.86);
        assert!(averaged.net > actual_net);
        assert_eq!(averaged.working_hours, 168.0);
        assert_eq!(averaged.actual_working_hours, 160.0);
        assert_eq!(averaged.overtime_hours, 10.0);
        assert_eq!(averaged.total_hours, 178.0);
        assert!(averaged.gross_derived);
        approx(averaged.overtime_pay, (averaged.gross - 1000.0 - payments.gross) * 20.0 / 188.0);

        // Neither the manual fallback nor the saved target changes with the mode.
        assert_eq!(md.gross_salary, "1600");
        assert_eq!(md.net_hourly_target, Some(15.0));
        md.hours_basis = HoursBasis::Actual;
        let restored = compute_for(&md, Month::December, 2026, &schedule, &tax, 168.0);
        approx(restored.gross, actual_gross);
        approx(restored.net, actual_net);
    }

    #[test]
    fn average_mode_zero_or_invalid_norm_stays_finite_and_preserves_manual_net() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.hours_basis = HoursBasis::Average;
        let actual = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);

        for norm in [0.0, -10.0, f64::NAN, f64::INFINITY] {
            let s = compute_for(&md, Month::December, 2026, &schedule, &tax, norm);
            assert_eq!(s.working_hours, 0.0, "{norm}");
            assert_eq!(s.actual_working_hours, 176.0, "{norm}");
            assert_eq!(s.total_hours, 0.0, "{norm}");
            assert_eq!(s.net_hourly_rate, 0.0, "{norm}");
            assert_eq!(s.overtime_pay, 0.0, "{norm}");
            assert_eq!(s.working_hours_pay, 0.0, "{norm}");
            assert!(s.net.is_finite(), "{norm}");
            approx(s.gross, actual.gross);
            approx(s.net, actual.net);
            approx(s.ndfl, actual.ndfl);
            assert!(!s.gross_derived, "{norm}");
        }

        // A saved target cannot be satisfied without any paid weighted hours,
        // and must not silently fall back to the manual Gross.
        md.net_hourly_target = Some(10.0);
        for norm in [0.0, -10.0, f64::NAN, f64::INFINITY] {
            let s = compute_for(&md, Month::December, 2026, &schedule, &tax, norm);
            assert!(!s.gross_derived, "{norm}");
            assert_eq!(s.gross, 0.0, "{norm}");
            assert_eq!(s.net, 0.0, "{norm}");
            assert_eq!(s.net_hourly_rate, 0.0, "{norm}");
            assert!(s.net_hourly_rate.is_finite(), "{norm}");
        }
        md.net_hourly_target = None;

        // Actual overtime with a non-zero coefficient still supplies weighted
        // hours when the regular norm is zero.
        md.overtime_preset = OvertimeRatePreset::X2;
        md.days.insert(1, DayEntry { work_hours: Some(0.0), overtime_hours: 3.0 });
        let with_overtime = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(with_overtime.working_hours, 0.0);
        assert_eq!(with_overtime.overtime_hours, 3.0);
        assert_eq!(with_overtime.total_hours, 3.0);
        approx(with_overtime.net_hourly_rate, with_overtime.hours_net_pool / 6.0);
        approx(with_overtime.overtime_pay, with_overtime.gross_hours_pool);
        approx(with_overtime.net, actual.net);
    }

    #[test]
    fn compute_state_resolves_average_for_the_selected_year() {
        let mut state = AppState::default();
        state.current_year = 2026;
        state.current_month = Month::December;
        let md = state.current_mut();
        assert_eq!(md.hours_basis, HoursBasis::Average);
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();

        let automatic = compute(&state);
        assert_eq!(automatic.working_hours, 169.3333);
        assert_eq!(automatic.actual_working_hours, 176.0);
        assert!(automatic.net_hourly_rate > 0.0);
        let automatic_rate = automatic.net_hourly_rate;

        state.average_norms.insert(2026, 168.0);
        let custom = compute(&state);
        assert_eq!(custom.working_hours, 168.0);
        assert!(custom.net_hourly_rate > automatic_rate);

        state.current_mut().hours_basis = HoursBasis::Actual;
        let actual = compute(&state);
        assert_eq!(actual.working_hours, 176.0);
        approx(actual.net_hourly_rate, actual.hours_net_pool / 176.0);
    }

    #[test]
    fn selected_precision_controls_auto_norm_and_recomputes_target_results() {
        use crate::precision::fmt_money;

        let schedule = WorkSchedule::default();
        let months = BTreeMap::new();
        let overrides = BTreeMap::new();
        let expected = [
            (Precision::Thousandths, 169.333),
            (Precision::TenThousandths, 169.3333),
            (Precision::HundredThousandths, 169.33333),
        ];
        let mut state = AppState::default();
        state.current_year = 2026;
        state.current_month = Month::December;
        let md = state.current_mut();
        md.base_salary = "1000".into();
        md.net_hourly_target = Some(10.1234);
        let mut gross_values = Vec::new();
        let mut net_values = Vec::new();
        for (precision, hours) in expected {
            let norm = resolve_average_norm_with_precision(2026, &months, &schedule, &overrides, precision);
            assert_eq!(norm.monthly_hours, hours);
            state.precision = precision;
            let stats = compute(&state);
            assert_eq!(stats.working_hours, hours);
            assert!(stats.gross_derived);
            let gross = fmt_money(stats.gross, precision);
            let net = fmt_money(stats.net, precision);
            let places = precision.decimals() as usize;
            assert_eq!(gross.split(',').nth(1).unwrap().len(), places, "{gross}");
            assert_eq!(net.split(',').nth(1).unwrap().len(), places, "{net}");
            gross_values.push(gross);
            net_values.push(net);
        }
        assert_ne!(gross_values[0], gross_values[1]);
        assert_ne!(gross_values[1], gross_values[2]);
        assert_ne!(net_values[0], net_values[1]);
        assert_ne!(net_values[1], net_values[2]);
        assert_eq!(state.current_ref().unwrap().net_hourly_target, Some(10.1234));
    }

    #[test]
    fn every_terminal_money_result_rounds_to_selected_digits_and_net_balances_gross() {
        use crate::precision::fmt_money;

        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let md = sample_month_with_payments();
        for precision in Precision::ALL {
            let s = compute_for_precision(&md, Month::December, 2026, &schedule, &tax, 0.0, precision);
            for (name, value) in [
                ("gross", s.gross), ("net", s.net), ("ndfl", s.ndfl), ("fszen", s.fszen),
                ("union", s.union), ("payments tax", s.payments_tax), ("deduction", s.deduction),
                ("gross hourly", s.gross_hourly_rate), ("net hourly", s.net_hourly_rate),
                ("gross overtime", s.overtime_pay), ("net overtime", s.net_overtime_pay),
            ] {
                let formatted = fmt_money(value, precision);
                let digits = formatted.split(',').nth(1).unwrap_or_else(|| panic!("{name}: {formatted}"));
                assert_eq!(digits.len(), precision.decimals() as usize, "{name}: {formatted}");
            }
            let balance = terminal(s.gross - s.ndfl - s.fszen - s.union - s.payments_tax, precision);
            assert_eq!(balance, s.net, "{precision:?}");
        }
    }

    #[test]
    fn hourly_and_overtime_rows_expose_both_gross_and_net_reference_amounts() {
        use crate::precision::{fmt_hours, fmt_money};

        let schedule = WorkSchedule::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "3000".into();
        md.hours_basis = HoursBasis::Average;
        md.overtime_preset = OvertimeRatePreset::X2;
        md.days.insert(5, DayEntry { work_hours: Some(8.0), overtime_hours: 5.0 });
        // N = 90, O = 5, k = 2 => W = 100 weighted hours.
        for precision in Precision::ALL {
            let s = compute_for_precision(&md, Month::December, 2026, &schedule, &TaxSettings::default(), 90.0, precision);
            assert_eq!(s.total_hours, 95.0);
            assert_eq!(fmt_money(s.gross_hourly_rate, precision), fmt_money(20.0, precision));
            assert_eq!(fmt_money(s.net_hourly_rate, precision), fmt_money(17.2, precision));
            assert_eq!(fmt_money(s.overtime_pay, precision), fmt_money(200.0, precision));
            assert_eq!(fmt_money(s.net_overtime_pay, precision), fmt_money(172.0, precision));
            assert_eq!(fmt_hours(s.working_hours, precision), "90");
            assert_eq!(fmt_hours(s.overtime_hours, precision), "5");
        }
    }

    #[test]
    fn computed_tax_ties_round_half_away_from_exact_decimal_products() {
        use crate::precision::fmt_money;

        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.gross_salary = "200.45".into();
        // Exact: NDFL = (200.45 - 177.60) * 0.13 = 2.9705, FSZN = 2.0045.
        let p3 = compute_for_precision(&md, Month::January, 2027, &schedule, &tax, 0.0, Precision::Thousandths);
        assert_eq!(fmt_money(p3.ndfl, Precision::Thousandths), "2,971");
        assert_eq!(fmt_money(p3.fszen, Precision::Thousandths), "2,005");
        assert_eq!(fmt_money(p3.net, Precision::Thousandths), "195,474");
        assert_eq!(p3.net, p3.gross - p3.ndfl - p3.fszen);

        md.gross_salary = "204.015".into();
        // Exact: NDFL = 26.415 * 0.13 = 3.43395, FSZN = 2.04015.
        let p4 = compute_for_precision(&md, Month::January, 2027, &schedule, &tax, 0.0, Precision::TenThousandths);
        assert_eq!(fmt_money(p4.ndfl, Precision::TenThousandths), "3,4340");
        assert_eq!(fmt_money(p4.fszen, Precision::TenThousandths), "2,0402");
        assert_eq!(fmt_money(p4.net, Precision::TenThousandths), "198,5408");
        assert_eq!(p4.net, p4.gross - p4.ndfl - p4.fszen);
    }

    #[test]
    fn stale_unrounded_target_is_defensively_rounded_before_the_formula() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut stale = MonthData::new_default();
        stale.base_salary = "1000".into();
        stale.net_hourly_target = Some(10.12345);
        let mut stored = stale.clone();
        stored.net_hourly_target = Some(10.123);
        let from_stale = compute_for_precision(
            &stale, Month::December, 2026, &schedule, &tax, 0.0, Precision::Thousandths,
        );
        let from_stored = compute_for_precision(
            &stored, Month::December, 2026, &schedule, &tax, 0.0, Precision::Thousandths,
        );
        assert!(from_stale.gross_derived);
        assert_eq!(from_stale.gross, from_stored.gross);
        assert_eq!(from_stale.net, from_stored.net);
        assert_eq!(stale.net_hourly_target, Some(10.12345));
    }

    #[test]
    fn manual_overtime_entry_distributes_at_the_selected_precision() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        for (precision, expected) in [
            (Precision::Thousandths, 1.235),
            (Precision::TenThousandths, 1.2345),
            (Precision::HundredThousandths, 1.2345),
        ] {
            let mut md = MonthData::new_default();
            set_manual_overtime_with_precision(&mut md, Month::December, 2026, &schedule, 1.2345, precision);
            let stats = compute_for_precision(&md, Month::December, 2026, &schedule, &tax, 0.0, precision);
            assert_eq!(stats.overtime_hours, expected, "{precision:?}");
        }
        let mut md = MonthData::new_default();
        set_manual_overtime_with_precision(&mut md, Month::December, 2026, &schedule, 1.23456, Precision::TenThousandths);
        let stats = compute_for_precision(&md, Month::December, 2026, &schedule, &tax, 0.0, Precision::TenThousandths);
        assert_eq!(stats.overtime_hours, 1.2346);
    }

    #[test]
    fn base_only_is_gross_and_produces_real_net_and_base_hourly_rate() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(s.income_mode, IncomeMode::BaseAccrual);
        assert_eq!(s.gross, 1000.0);
        assert_eq!(s.overtime_rate_source, OvertimeRateSource::Unpaid);
        approx(s.ndfl, (1000.0 - 177.6) * 0.13);
        approx(s.fszen, 10.0);
        approx(s.net, 883.088);
        assert!((s.gross_hourly_rate - 1000.0 / 176.0).abs() < 0.0001);
        assert!((s.net_hourly_rate - 1000.0 * 0.86 / 176.0).abs() < 0.0001);
        assert_eq!(s.overtime_pay, 0.0);
        assert_eq!(s.net_overtime_pay, 0.0);
    }

    #[test]
    fn custom_gross_overtime_rate_is_multiplied_and_accrued_with_base_and_payments() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary.clear();
        md.overtime_preset = OvertimeRatePreset::X15;
        md.overtime_custom = 1.5;
        md.overtime_gross_rate = "10".into();
        // Saturday 5 December 2026 permits up to twelve overtime hours.
        md.days.insert(5, DayEntry { work_hours: None, overtime_hours: 5.0 });
        md.payments.push(Payment {
            id: "bonus".into(), amount: "100".into(), frequency: PaymentFrequency::Monthly,
            enabled: true, taxed: true, tax_ndfl: true, tax_fszn: false, tax_union: false,
            ..Payment::default()
        });
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(s.income_mode, IncomeMode::BaseAccrual);
        assert_eq!(s.overtime_rate_source, OvertimeRateSource::ManualGrossRate);
        assert_eq!(s.overtime_hours, 5.0);
        approx(s.overtime_pay, 75.0);
        approx(s.net_overtime_pay, 64.5);
        approx(s.gross, 1175.0);
        approx(s.payments_gross, 100.0);
        approx(s.payments_tax, 13.0);
        // Salary part 1000 + 75; the payment's own NDFL is charged separately.
        approx(s.ndfl, (1075.0 - 177.6) * 0.13);
        approx(s.fszen, 10.75);
        approx(s.net, 1175.0 - s.ndfl - s.fszen - 13.0);
        assert!((s.gross_hourly_rate - 1000.0 / 176.0).abs() < 0.0001);
        assert!((s.net_hourly_rate - 1000.0 * 0.86 / 176.0).abs() < 0.0001);
    }

    #[test]
    fn custom_rate_inside_manual_gross_is_only_a_share_and_does_not_change_monthly_totals() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.overtime_preset = OvertimeRatePreset::X15;
        md.overtime_custom = 1.5;
        md.days.insert(5, DayEntry { work_hours: None, overtime_hours: 5.0 });
        let before = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        md.overtime_gross_rate = "10".into();
        let after = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(after.income_mode, IncomeMode::ManualGross);
        assert_eq!(after.overtime_rate_source, OvertimeRateSource::ManualGrossRate);
        assert_eq!(after.gross, before.gross);
        assert_eq!(after.net, before.net);
        assert_eq!(after.ndfl, before.ndfl);
        assert_eq!(after.fszen, before.fszen);
        approx(after.overtime_pay, 75.0);
        approx(after.net_overtime_pay, 64.5);
        approx(after.working_hours_pay, 1525.0);
        assert!((after.gross_hourly_rate - 1525.0 / 176.0).abs() < 0.0001);
        assert!((after.net_hourly_rate - 1525.0 * 0.86 / 176.0).abs() < 0.0001);
        assert_eq!(md.gross_salary, "1600");

        // An oversized payout cannot make the regular hourly reference negative.
        md.overtime_gross_rate = "500".into();
        let oversized = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(oversized.gross, 1600.0);
        assert_eq!(oversized.working_hours_pay, 0.0);
        assert_eq!(oversized.gross_hourly_rate, 0.0);
        assert!(oversized.gross_hourly_rate.is_finite());
    }

    #[test]
    fn custom_rate_pauses_a_saved_target_and_manual_total_restores_without_rewriting_it() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.net_hourly_target = Some(15.0);
        let targeted = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(targeted.income_mode, IncomeMode::HourlyTarget);
        assert!(targeted.gross_derived);
        approx(targeted.net_hourly_rate, 15.0);
        md.overtime_gross_rate = "10".into();
        let paused = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(paused.income_mode, IncomeMode::ManualGross);
        assert!(!paused.gross_derived);
        assert_eq!(paused.gross, 1600.0);
        assert_eq!(md.net_hourly_target, Some(15.0));
        md.overtime_gross_rate.clear();
        let restored = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(restored.income_mode, IncomeMode::HourlyTarget);
        approx(restored.gross, targeted.gross);
    }

    #[test]
    fn weekday_limit_is_four_weekend_limit_is_twelve_and_migration_backs_up_only_changes() {
        assert_eq!(overtime_day_limit(2027, Month::March, 1), 4.0);
        assert_eq!(overtime_day_limit(2027, Month::March, 6), 12.0);
        assert_eq!(overtime_day_limit(2027, Month::March, 7), 12.0);
        let schedule = WorkSchedule::default();
        let mut md = MonthData::new_default();
        md.days.insert(1, DayEntry { work_hours: Some(8.0), overtime_hours: 8.0 });
        md.days.insert(6, DayEntry { work_hours: None, overtime_hours: 12.0 });
        assert!(overtime_needs_clamp(&md, Month::March, 2027));
        let computed = compute_for(&md, Month::March, 2027, &schedule, &TaxSettings::default(), 0.0);
        assert_eq!(computed.overtime_hours, 16.0, "defensive read caps weekday at 4");
        assert!(clamp_overtime(&mut md, Month::March, 2027));
        assert_eq!(md.days[&1].overtime_hours, 4.0);
        assert_eq!(md.days[&6].overtime_hours, 12.0);
        assert_eq!(md.days[&1].work_hours, Some(8.0));
        assert!(!clamp_overtime(&mut md, Month::March, 2027));
        assert!(!overtime_needs_clamp(&md, Month::March, 2027));
    }

    #[test]
    fn linked_own_rate_follows_regular_gross_hourly_and_updates_overtime() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "2350".into();
        md.overtime_preset = OvertimeRatePreset::X2;
        md.overtime_custom = 2.0;
        md.days.insert(1, DayEntry { work_hours: None, overtime_hours: 1.0 });
        md.link_own_rate_to_hourly = true;
        md.overtime_gross_rate = "999".into();
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(s.income_mode, IncomeMode::BaseAccrual);
        assert_eq!(s.overtime_rate_source, OvertimeRateSource::LinkedToHourly);
        let rate = 2350.0 / s.working_hours;
        assert!((s.gross_hourly_rate - rate).abs() < 0.0001);
        approx(s.overtime_pay, rate * 2.0);
        approx(s.gross, 2350.0 + rate * 2.0);
        approx(s.net, s.gross - s.ndfl - s.fszen - s.union - s.payments_tax);
        assert_eq!(md.overtime_gross_rate, "999", "derived value is never written back");

        md.base_salary = "4700".into();
        let doubled = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert!((doubled.gross_hourly_rate - 2.0 * s.gross_hourly_rate).abs() < 0.0002);
        assert!((doubled.overtime_pay - 2.0 * s.overtime_pay).abs() < 0.0002);

        md.overtime_preset = OvertimeRatePreset::Custom;
        md.overtime_custom = 1.25;
        let changed = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        approx(changed.overtime_pay, doubled.gross_hourly_rate * 1.25);
        approx(changed.gross, 4700.0 + changed.overtime_pay);
    }

    #[test]
    fn linked_manual_gross_keeps_totals_and_matches_its_own_gross_rate() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.overtime_preset = OvertimeRatePreset::X15;
        md.overtime_custom = 1.5;
        md.days.insert(5, DayEntry { work_hours: None, overtime_hours: 5.0 });
        let before = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        md.link_own_rate_to_hourly = true;
        md.overtime_gross_rate = "10".into();
        let linked = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(linked.income_mode, IncomeMode::ManualGross);
        assert_eq!(linked.overtime_rate_source, OvertimeRateSource::LinkedToHourly);
        assert_eq!(linked.gross, before.gross);
        assert_eq!(linked.net, before.net);
        assert_eq!(linked.ndfl, before.ndfl);
        assert_eq!(linked.fszen, before.fszen);
        let rate = (1600.0 - linked.payments_gross) / (linked.working_hours + 7.5);
        assert!((linked.gross_hourly_rate - rate).abs() < 0.0001);
        assert!((linked.overtime_pay - linked.gross_hourly_rate * 7.5).abs() < 0.02);
        assert!((linked.working_hours_pay - linked.gross_hourly_rate * linked.working_hours).abs() < 0.02);
        approx(linked.working_hours_pay + linked.overtime_pay, 1600.0);
        assert!(linked.net_hourly_rate > 0.0);
        assert!(linked.gross_hourly_rate.is_finite());
    }

    #[test]
    fn linked_target_stays_a_target_and_manual_rate_returns_when_unlinked() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.net_hourly_target = Some(15.0);
        let target_reference = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        md.overtime_gross_rate = "10".into();
        let paused_reference = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        md.link_own_rate_to_hourly = true;
        let linked = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(linked.income_mode, IncomeMode::HourlyTarget);
        assert!(linked.gross_derived);
        assert_eq!(linked.overtime_rate_source, OvertimeRateSource::LinkedToHourly);
        assert_eq!(linked.gross, target_reference.gross);
        assert_eq!(linked.net, target_reference.net);
        assert_eq!(linked.gross_hourly_rate, target_reference.gross_hourly_rate);
        assert_eq!(md.overtime_gross_rate, "10");
        md.link_own_rate_to_hourly = false;
        let restored = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
        assert_eq!(restored.income_mode, IncomeMode::ManualGross);
        assert_eq!(restored.gross, paused_reference.gross);
        assert_eq!(restored.net, paused_reference.net);
    }

    #[test]
    fn linked_rate_is_finite_for_zero_hours_zero_income_and_no_overtime() {
        let schedule = WorkSchedule::default();
        let tax = TaxSettings::default();
        let mut md = MonthData::new_default();
        md.link_own_rate_to_hourly = true;
        for (base, gross) in [("", ""), ("0", ""), ("1000", "0"), ("1000", "1600")] {
            md.base_salary = base.into();
            md.gross_salary = gross.into();
            let s = compute_for(&md, Month::December, 2026, &schedule, &tax, 0.0);
            assert!(s.gross_hourly_rate.is_finite() && s.gross_hourly_rate >= 0.0);
            assert!(s.net_hourly_rate.is_finite() && s.net_hourly_rate >= 0.0);
            assert!(s.overtime_pay.is_finite() && s.overtime_pay >= 0.0);
        }
        let mut zero_hours = MonthData::new_default();
        zero_hours.link_own_rate_to_hourly = true;
        zero_hours.gross_salary = "1600".into();
        zero_hours.days.insert(1, DayEntry { work_hours: Some(0.0), overtime_hours: 1.0 });
        let empty = compute_for(&zero_hours, Month::December, 2026, &WorkSchedule { hours: [0.0; 7] }, &tax, 0.0);
        assert_eq!(empty.gross_hourly_rate, 0.0);
        assert_eq!(empty.overtime_pay, 0.0);
    }

    #[test]
    fn custom_holidays_are_non_working_and_can_be_one_off_or_annual() {
        let schedule = WorkSchedule::default();
        let md = MonthData::new_default();
        let one_off = CustomHoliday {
            id: 1, year: Some(2026), month: Month::December, day: 1,
            name: "Personal day".into(), enabled: true,
        };
        let base = month_days(&md, Month::December, 2026, &schedule);
        let with = month_days_with_custom(&md, Month::December, 2026, &schedule, &[one_off.clone()]);
        assert!(with[0].holiday);
        assert_eq!(with[0].work_hours, 0.0);
        assert_eq!(base.iter().map(|d| d.work_hours).sum::<f64>() - with.iter().map(|d| d.work_hours).sum::<f64>(), 8.0);
        assert!(!month_days_with_custom(&md, Month::December, 2027, &schedule, &[one_off.clone()])[0].holiday);
        let annual = CustomHoliday { year: None, ..one_off.clone() };
        assert!(month_days_with_custom(&md, Month::December, 2027, &schedule, &[annual])[0].holiday);
        let disabled = CustomHoliday { enabled: false, ..one_off.clone() };
        assert!(!month_days_with_custom(&md, Month::December, 2026, &schedule, &[disabled])[0].holiday);

        let precision = Precision::TenThousandths;
        let empty = BTreeMap::new();
        let overrides = BTreeMap::new();
        let baseline = resolve_average_norm_with_custom(2026, &empty, &schedule, &overrides, precision, &[]);
        let changed = resolve_average_norm_with_custom(2026, &empty, &schedule, &overrides, precision, &[one_off]);
        assert_eq!(baseline.annual_hours, 2032.0);
        assert_eq!(changed.annual_hours, 2024.0);
        assert_eq!(changed.monthly_hours, 168.6667);
    }

    #[test]
    fn custom_holiday_is_skipped_when_distributing_overtime_and_affects_periodicity() {
        let schedule = WorkSchedule::default();
        let holiday = CustomHoliday {
            id: 7, year: Some(2026), month: Month::December, day: 1,
            name: String::new(), enabled: true,
        };
        let mut md = MonthData::new_default();
        set_manual_overtime_with_custom(&mut md, Month::December, 2026, &schedule, 4.0, Precision::TenThousandths, &[holiday.clone()]);
        assert!(!md.days.contains_key(&1), "holiday must not receive overtime");
        assert_eq!(md.days.get(&2).map(|d| d.overtime_hours), Some(4.0));
        let days = month_days_with_custom(&md, Month::December, 2026, &schedule, &[holiday]);
        assert!(days[0].is_weekend_for_periodicity());
        assert!(!days[0].is_working());
    }
}
