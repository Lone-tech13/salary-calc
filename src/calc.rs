use chrono::{Datelike, NaiveDate, Weekday};
use crate::models::{
    AppState, DayEntry, Month, MonthData, Payment, PaymentFrequency, TaxSettings, WorkSchedule,
};
use crate::holidays;

pub struct Stats {
    /// Manually entered total gross. It already includes Base salary and Other payments.
    pub gross: f64,
    /// True when `gross` was derived from `MonthData::net_hourly_target`.
    pub gross_derived: bool,
    pub working_days: u32,
    pub working_hours: f64,
    pub overtime_hours: f64,
    pub overtime_rate: f64,
    /// Reference gross share of the entered Gross attributable to overtime.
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
    /// Gross amount left for hours after removing Base and Other payments before taxes.
    #[allow(dead_code)]
    pub gross_hours_pool: f64,
    /// After-tax hours-only pool used for the net hourly rate.
    #[allow(dead_code)]
    pub hours_net_pool: f64,
    /// Take-home pay for one regular hour, excluding Base and Other payments.
    pub net_hourly_rate: f64,
    /// Other payments before taxes.
    pub payments_gross: f64,
    /// Taxes withheld from other payments.
    pub payments_tax: f64,
    /// Positive gross of payments whose `taxed` flag is enabled. This is the
    /// base for the effective percentage shown next to the payments tax.
    pub payments_taxable_gross: f64,
    /// Other payments contribution to NET (gross minus payment taxes).
    pub payments_net: f64,
}

pub fn parse_money(text: &str) -> f64 {
    let cleaned: String = text.chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    cleaned.replace(',', ".").trim_end_matches('.').parse().unwrap_or(0.0)
}

/// Money parser that keeps a leading minus sign (used for other payments / fines).
pub fn parse_signed_money(text: &str) -> f64 {
    let trimmed = text.trim();
    let negative = trimmed.starts_with('-') || trimmed.starts_with('−') || trimmed.starts_with('–');
    let cleaned: String = trimmed.chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    let value: f64 = cleaned.replace(',', ".").trim_end_matches('.').parse().unwrap_or(0.0);
    if negative && value != 0.0 { -value } else { value }
}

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

fn weekday_idx(w: Weekday) -> usize {
    match w {
        Weekday::Mon => 0, Weekday::Tue => 1, Weekday::Wed => 2,
        Weekday::Thu => 3, Weekday::Fri => 4, Weekday::Sat => 5, Weekday::Sun => 6,
    }
}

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
    let date = NaiveDate::from_ymd_opt(year, month.index() + 1, day as u32)
        .expect("day belongs to the month");
    let wi = weekday_idx(date.weekday());
    let holiday = holidays::is_enabled(md, year, month, day);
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
    DayInfo { day, weekday_idx: wi, holiday, work_hours, overtime_hours }
}

pub fn month_days(md: &MonthData, month: Month, year: i32, schedule: &WorkSchedule) -> Vec<DayInfo> {
    (1..=month.days_in_month(year))
        .map(|day| make_day_info(md, month, year, schedule, day))
        .collect()
}

/// Weekday index of the first day of the month (0 = Monday).
pub fn first_weekday_idx(year: i32, month: Month) -> usize {
    let date = NaiveDate::from_ymd_opt(year, month.index() + 1, 1)
        .expect("valid first day of month");
    weekday_idx(date.weekday())
}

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
pub fn compute_payments(
    md: &MonthData, days: &[DayInfo], days_in_month: u8, tax: &TaxSettings,
) -> PaymentsBreakdown {
    let mut out = PaymentsBreakdown::default();
    for p in &md.payments {
        if !p.enabled { continue; }
        let amount = parse_signed_money(&p.amount);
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

/// Flat percentage factor used only by the hours-only hourly-rate formula.
///
/// It deliberately ignores the standard deduction, children and progressive
/// NDFL bands: those belong to the full monthly NET calculation.
fn salary_net_factor(tax: &TaxSettings) -> f64 {
    let mut withheld = 0.0;
    if tax.ndfl_enabled { withheld += tax.ndfl_rate; }
    if tax.fszn_enabled { withheld += tax.fszn_rate; }
    if tax.union_enabled { withheld += tax.union_rate; }
    if !withheld.is_finite() {
        return 0.0;
    }
    (1.0 - withheld).clamp(0.0, 1.0)
}

/// Gross needed to hit the saved take-home hourly target under the same
/// hours-only formula that defines `Stats::net_hourly_rate`.
///
/// The flat factor deliberately mirrors the displayed hourly-rate definition:
/// deductions, children and progressive NDFL still affect the full monthly NET,
/// but are not part of this inverse. Returns `None` when the target cannot be
/// reached (no paid hours, 100%+ withholding, or a non-finite result).
pub fn derive_gross_for_hourly_target(
    md: &MonthData, month: Month, year: i32,
    schedule: &WorkSchedule, tax: &TaxSettings,
) -> Option<f64> {
    let target = md.net_hourly_target?;
    if !target.is_finite() || target <= 0.0 {
        return None;
    }
    let days = month_days(md, month, year, schedule);
    let working_hours: f64 = days.iter().map(|d| d.work_hours).sum();
    let overtime_hours: f64 = days.iter().map(|d| d.overtime_hours).sum();
    let overtime_rate = md.overtime_preset.value(md.overtime_custom);
    let weighted_hours = working_hours + overtime_hours * overtime_rate;
    if !weighted_hours.is_finite() || weighted_hours <= 0.0 {
        return None;
    }
    let factor = salary_net_factor(tax);
    if !factor.is_finite() || factor <= 0.0 {
        return None;
    }
    let payments = compute_payments(md, &days, month.days_in_month(year), tax);
    let base_salary = parse_money(&md.base_salary);
    let gross = base_salary + (target * weighted_hours + payments.net) / factor;
    if gross.is_finite() && gross > 0.0 {
        Some(gross)
    } else {
        None
    }
}

pub fn compute(state: &AppState) -> Stats {
    let empty = MonthData::new_default();
    let md = state.current_ref().unwrap_or(&empty);
    compute_for(md, state.current_month, state.current_year, &state.schedule, &state.tax)
}

pub fn compute_for(
    md: &MonthData, month: Month, year: i32,
    schedule: &WorkSchedule, tax: &TaxSettings,
) -> Stats {
    let base_salary = parse_money(&md.base_salary);
    let manual_gross = parse_money(&md.gross_salary);
    let derived_gross = derive_gross_for_hourly_target(md, month, year, schedule, tax);
    let gross_derived = derived_gross.is_some();
    let gross = match derived_gross {
        Some(value) => value,
        None if md.net_hourly_target.is_some() => 0.0,
        None => manual_gross,
    };
    let days = month_days(md, month, year, schedule);

    let working_days = days.iter().filter(|d| d.work_hours > 0.0).count() as u32;
    let working_hours: f64 = days.iter().map(|d| d.work_hours).sum();
    let overtime_hours: f64 = days.iter().map(|d| d.overtime_hours).sum();
    let overtime_rate = md.overtime_preset.value(md.overtime_custom);

    let total_hours = working_hours + overtime_hours;
    let weighted_hours = working_hours + overtime_hours * overtime_rate;

    // Gross is now the total source of the month's pay. Until a positive
    // amount is entered, stored Other payments must not produce a standalone
    // NET from an empty Gross.
    let has_gross = gross > 0.0;
    let payments = if has_gross {
        compute_payments(md, &days, month.days_in_month(year), tax)
    } else {
        PaymentsBreakdown::default()
    };
    // The manually entered Gross includes Other payments. Remove their gross
    // part before applying the ordinary salary tax rules, otherwise a bonus
    // would be taxed once as salary and again as a payment.
    let salary_part = (gross - payments.gross).max(0.0);
    let tr = if has_gross {
        apply_taxes(salary_part, tax)
    } else {
        TaxResult { net: 0.0, ndfl: 0.0, fszen: 0.0, union: 0.0, deduction: 0.0 }
    };

    // Hours-only pools used by the implied hourly rates. The full NET above
    // also contains Base and Other payments and is not divided by hours.
    let gross_hours_pool = (gross - base_salary - payments.gross).max(0.0);
    let hours_net_pool = ((gross - base_salary) * salary_net_factor(tax) - payments.net).max(0.0);

    let (net_hourly_rate, working_hours_pay, overtime_pay) =
        if weighted_hours > 0.0 && weighted_hours.is_finite() {
            let gross_rate = gross_hours_pool / weighted_hours;
            (
                hours_net_pool / weighted_hours,
                gross_hours_pool * working_hours / weighted_hours,
                gross_rate * overtime_hours * overtime_rate,
            )
        } else {
            (0.0, 0.0, 0.0)
        };

    Stats {
        gross, gross_derived, working_days, working_hours,
        overtime_hours, overtime_rate, overtime_pay, total_hours,
        net: tr.net + payments.net, ndfl: tr.ndfl, fszen: tr.fszen,
        union: tr.union, deduction: tr.deduction,
        working_hours_pay, gross_hours_pool, hours_net_pool,
        net_hourly_rate,
        payments_gross: payments.gross,
        payments_tax: payments.tax,
        payments_taxable_gross: payments.taxable_gross,
        payments_net: payments.net,
    }
}

struct TaxResult { net: f64, ndfl: f64, fszen: f64, union: f64, deduction: f64 }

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
/// timesheet (Mon-Fri, not a holiday, non-zero working hours), at most 12 overtime hours per day.
/// Decrease: subtract the difference from the last day of the month that has overtime hours;
/// working hours are never touched.
pub fn set_manual_overtime(
    md: &mut MonthData, month: Month, year: i32, schedule: &WorkSchedule, target: f64,
) {
    let target = if target.is_finite() { round2(target.max(0.0)) } else { 0.0 };
    let days_in_month = month.days_in_month(year);
    let current: f64 = md.days.iter()
        .filter(|(day, _)| **day >= 1 && **day <= days_in_month)
        .map(|(_, entry)| entry.overtime_hours.max(0.0))
        .sum();
    let current = round2(current);
    if (target - current).abs() < 0.005 { return; }

    if target > current {
        let mut remaining = round2(target - current);
        for day in 1..=days_in_month {
            if remaining <= 0.0 { break; }
            let info = make_day_info(md, month, year, schedule, day);
            if !info.is_working() { continue; }
            let existing = md.days.get(&day).map(|e| e.overtime_hours.max(0.0)).unwrap_or(0.0);
            let room = (12.0 - existing).max(0.0);
            if room <= 0.0 { continue; }
            let add = remaining.min(room);
            let new_value = round2(existing + add);
            md.days.entry(day).or_insert_with(DayEntry::default).overtime_hours = new_value;
            remaining = round2(remaining - add);
        }
    } else {
        let mut remaining = round2(current - target);
        for day in (1..=days_in_month).rev() {
            if remaining <= 0.0 { break; }
            let existing = md.days.get(&day).map(|e| e.overtime_hours.max(0.0)).unwrap_or(0.0);
            if existing <= 0.0 { continue; }
            let take = remaining.min(existing);
            let new_value = round2((existing - take).max(0.0));
            if let Some(entry) = md.days.get_mut(&day) {
                entry.overtime_hours = new_value;
            }
            remaining = round2(remaining - take);
        }
    }
}

/// Migrate old saved months: the legacy manually entered OVERTIME HOURS text becomes a
/// monthly timesheet distribution. Idempotent: the legacy string is cleared after migration.
pub fn migrate_state(state: &mut AppState) {
    let schedule = state.schedule;
    let keys: Vec<String> = state.months.keys().cloned().collect();
    for key in keys {
        let (year, month) = AppState::parse_key(&key);
        let Some(md) = state.months.get_mut(&key) else { continue; };
        let has_timesheet_overtime = md.days.values().any(|d| d.overtime_hours > 0.0);
        if !has_timesheet_overtime && !md.overtime_hours.trim().is_empty() {
            let target = parse_money(&md.overtime_hours);
            if target > 0.0 {
                set_manual_overtime(md, month, year, &schedule, target);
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
        let before = compute_for(&md, Month::December, 2026, &schedule, &TaxSettings::default());
        md.days.insert(1, DayEntry { work_hours: Some(0.0), overtime_hours: 0.0 });
        let after = compute_for(&md, Month::December, 2026, &schedule, &TaxSettings::default());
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
        md.days.get_mut(&1).unwrap().overtime_hours = 10.0;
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
        assert!((a - b).abs() < 1e-8, "expected {b}, got {a}");
    }

    #[test]
    fn manual_gross_hours_net_rate_and_net_match_agreed_example() {
        let schedule = WorkSchedule::default();
        let mut tax = TaxSettings::default();
        tax.std_deduction = false;
        let md = sample_month_with_payments();
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);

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
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
        assert_eq!(s.gross, 1600.0);
        approx(s.net, 1600.0 - 208.0 - 16.0);
        approx(s.hours_net_pool, 600.0 * 0.86);
        approx(s.net_hourly_rate, 600.0 * 0.86 / 176.0);

        md.gross_salary.clear();
        let empty = compute_for(&md, Month::December, 2026, &schedule, &tax);
        assert_eq!(empty.gross, 0.0);
        assert_eq!(empty.net, 0.0);
        assert_eq!(empty.net_hourly_rate, 0.0);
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

        for empty_gross in ["", "  ", "0", "."] {
            md.gross_salary = empty_gross.into();
            let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
            assert_eq!(s.gross, 0.0, "input {empty_gross:?}");
            assert_eq!(s.net, 0.0, "input {empty_gross:?}");
            assert_eq!(s.ndfl, 0.0, "input {empty_gross:?}");
            assert_eq!(s.fszen, 0.0, "input {empty_gross:?}");
            assert_eq!(s.payments_gross, 0.0, "input {empty_gross:?}");
            assert_eq!(s.payments_net, 0.0, "input {empty_gross:?}");
            assert_eq!(s.net_hourly_rate, 0.0, "input {empty_gross:?}");
            assert_eq!(s.overtime_pay, 0.0, "input {empty_gross:?}");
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
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
        approx(s.payments_gross, 100.0);
        approx(s.payments_tax, 0.0);
        approx(s.hours_net_pool, 600.0 * 0.86 - 100.0);
        approx(s.gross_hours_pool, 500.0);
        approx(s.net, 1290.0 + 100.0);

        // Disabled bonus is inside manually entered G? No: it does not participate at all.
        md.payments[0].enabled = false;
        let disabled = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        let s2 = compute_for(&md2, Month::December, 2026, &schedule, &tax);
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
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
        assert_eq!(s.total_hours, 0.0);
        assert!(s.net_hourly_rate.is_finite());
        assert_eq!(s.net_hourly_rate, 0.0);
        assert_eq!(s.overtime_pay, 0.0);
        assert_eq!(s.working_hours_pay, 0.0);

        md.days.insert(1, DayEntry { work_hours: Some(0.0), overtime_hours: 5.0 });
        md.overtime_preset = OvertimeRatePreset::Custom;
        md.overtime_custom = 0.0;
        let zero_coefficient = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        md.days.insert(1, DayEntry { work_hours: None, overtime_hours: 10.0 });
        md.overtime_preset = OvertimeRatePreset::X1;
        let x1 = compute_for(&md, Month::December, 2026, &schedule, &tax);
        md.overtime_preset = OvertimeRatePreset::X2;
        let x2 = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        let s = compute_for(&md, Month::December, 2026, &schedule, &tax);
        approx(s.payments_gross, p_gross);
        approx(s.payments_net, p_net);
        approx(s.gross_hours_pool, 3000.0 - 1000.0 - p_gross);
        approx(s.hours_net_pool, 2000.0 * 0.86 - p_net);
        approx(s.net_hourly_rate, s.hours_net_pool / 176.0);
    }

    #[test]
    fn manual_overtime_increase_distributes_from_month_start_with_12h_cap() {
        let schedule = WorkSchedule::default();
        // March 2027 starts on Monday and has no holidays on 1-3 March.
        let mut md = MonthData::new_default();
        set_manual_overtime(&mut md, Month::March, 2027, &schedule, 25.5);
        let days = month_days(&md, Month::March, 2027, &schedule);
        let ot: Vec<f64> = days.iter().map(|d| d.overtime_hours).collect();
        assert!((ot[0] - 12.0).abs() < 1e-9, "day 1: {}", ot[0]);
        assert!((ot[1] - 12.0).abs() < 1e-9, "day 2: {}", ot[1]);
        assert!((ot[2] - 1.5).abs() < 1e-9, "day 3: {}", ot[2]);
        assert!(ot[3..].iter().all(|v| *v == 0.0));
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
        assert_eq!(by_day(5), 12.0);
        assert_eq!(by_day(6), 1.0);
        assert_eq!(by_day(7), 0.0);
        // Capacity overflow is clamped: huge target never exceeds 12 per eligible working day.
        let mut md2 = MonthData::new_default();
        set_manual_overtime(&mut md2, Month::January, 2027, &schedule, 500.0);
        let days2 = month_days(&md2, Month::January, 2027, &schedule);
        let eligible = days2.iter().filter(|d| d.is_working()).count() as f64;
        let total: f64 = days2.iter().map(|d| d.overtime_hours).sum();
        assert!((total - eligible * 12.0).abs() < 0.001);
        assert!(days2.iter().all(|d| d.overtime_hours <= 12.0 + 1e-9));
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
        let s = compute_for(&md, Month::December, 2026, &schedule, &TaxSettings::default());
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

        let first = compute_for(&md, Month::December, 2026, &schedule, &tax);
        assert!(first.gross_derived);
        approx(first.net_hourly_rate, 10.0);
        assert!(first.net > 0.0);
        assert!(first.gross > 1000.0);

        // Three overtime hours at the default x1.5 add 4.5 weighted hours.
        md.days.insert(1, DayEntry { work_hours: None, overtime_hours: 3.0 });
        let extra = compute_for(&md, Month::December, 2026, &schedule, &tax);
        assert!(extra.gross_derived);
        approx(extra.net_hourly_rate, 10.0);
        approx(extra.gross - first.gross, 10.0 * 3.0 * 1.5 / 0.86);

        // Raising Base raises the required Gross one-for-one while the target stays put.
        md.base_salary = "1200".into();
        let raised = compute_for(&md, Month::December, 2026, &schedule, &tax);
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

        let stats = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        let manual = compute_for(&md, Month::December, 2026, &schedule, &tax);
        assert!(!manual.gross_derived);
        approx(manual.gross, 1600.0);

        md.net_hourly_target = Some(10.0);
        let targeted = compute_for(&md, Month::December, 2026, &schedule, &tax);
        assert!(targeted.gross_derived);
        assert!((targeted.gross - 1600.0).abs() > 1.0);
        assert_eq!(md.gross_salary, "1600");

        md.net_hourly_target = None;
        let restored = compute_for(&md, Month::December, 2026, &schedule, &tax);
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
        let no_hours = compute_for(&md, Month::December, 2026, &zero_schedule, &TaxSettings::default());
        assert!(!no_hours.gross_derived);
        assert_eq!(no_hours.gross, 0.0);
        assert_eq!(no_hours.net, 0.0);
        assert_eq!(no_hours.net_hourly_rate, 0.0);

        let mut all_withheld = TaxSettings::default();
        all_withheld.ndfl_rate = 1.0;
        all_withheld.fszn_enabled = false;
        let impossible = compute_for(&md, Month::December, 2026, &schedule, &all_withheld);
        assert!(!impossible.gross_derived);
        assert_eq!(impossible.gross, 0.0);
        assert_eq!(impossible.net, 0.0);

        md.net_hourly_target = None;
        let restored = compute_for(&md, Month::December, 2026, &schedule, &TaxSettings::default());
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

}
