use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum Month {
    #[default] January = 0, February, March, April, May, June,
    July, August, September, October, November, December,
}
impl Month {
    pub const ALL: [Month; 12] = [
        Month::January, Month::February, Month::March, Month::April,
        Month::May, Month::June, Month::July, Month::August,
        Month::September, Month::October, Month::November, Month::December,
    ];
    pub fn from_index(i: u8) -> Self { Self::ALL[(i % 12) as usize] }
    pub fn index(self) -> u32 { self as u32 }
    pub fn name_en(self) -> &'static str {
        ["January","February","March","April","May","June",
         "July","August","September","October","November","December"][self as usize]
    }
    pub fn name_en_upper(self) -> &'static str {
        ["JANUARY","FEBRUARY","MARCH","APRIL","MAY","JUNE",
         "JULY","AUGUST","SEPTEMBER","OCTOBER","NOVEMBER","DECEMBER"][self as usize]
    }
    pub fn days_in_month(self, year: i32) -> u8 {
        match self {
            Month::January|Month::March|Month::May|Month::July
            |Month::August|Month::October|Month::December => 31,
            Month::April|Month::June|Month::September|Month::November => 30,
            Month::February => if is_leap(year) { 29 } else { 28 },
        }
    }
}
pub fn is_leap(y: i32) -> bool { (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 }

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct WorkSchedule { pub hours: [f32; 7] }
impl Default for WorkSchedule {
    fn default() -> Self { Self { hours: [8.0, 8.0, 8.0, 8.0, 8.0, 0.0, 0.0] } }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum OvertimeRatePreset { #[default] X1, X15, X2, Custom }
impl OvertimeRatePreset {
    pub fn value(self, custom: f64) -> f64 {
        match self { Self::X1 => 1.0, Self::X15 => 1.5, Self::X2 => 2.0, Self::Custom => custom }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct TaxSettings {
    pub ndfl_enabled: bool, pub ndfl_rate: f64,
    pub ndfl_progressive: bool, pub ndfl_prog_threshold: f64, pub ndfl_prog_rate: f64,
    pub fszn_enabled: bool, pub fszn_rate: f64,
    pub union_enabled: bool, pub union_rate: f64,
    pub std_deduction: bool, pub base_value: f64,
    pub children: u32, pub child_deduction: f64,
}
impl Default for TaxSettings {
    fn default() -> Self {
        Self {
            ndfl_enabled: true, ndfl_rate: 0.13,
            ndfl_progressive: false, ndfl_prog_threshold: 16_666.67, ndfl_prog_rate: 0.25,
            fszn_enabled: true, fszn_rate: 0.01,
            union_enabled: false, union_rate: 0.01,
            std_deduction: true, base_value: 37.0,
            children: 0, child_deduction: 59.0,
        }
    }
}
impl TaxSettings {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.ndfl_enabled { parts.push("NDFL"); }
        if self.fszn_enabled { parts.push("FSZN"); }
        if self.union_enabled { parts.push("Trade union"); }
        if parts.is_empty() { "No withholdings".into() } else { parts.join(" + ") }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum PaymentFrequency {
    #[default]
    Monthly,
    Weekdays,
    Weekends,
    Custom,
}
impl PaymentFrequency {
    pub const ALL: [PaymentFrequency; 4] = [
        PaymentFrequency::Monthly,
        PaymentFrequency::Weekdays,
        PaymentFrequency::Weekends,
        PaymentFrequency::Custom,
    ];
    pub fn label(self) -> &'static str {
        match self {
            PaymentFrequency::Monthly => "Once a month",
            PaymentFrequency::Weekdays => "Weekdays",
            PaymentFrequency::Weekends => "Weekends",
            PaymentFrequency::Custom => "Custom",
        }
    }
}

fn enabled_by_default() -> bool { true }

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Payment {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// Raw text as entered by the user; a leading minus sign is allowed (fines).
    #[serde(default)]
    pub amount: String,
    #[serde(default)]
    pub frequency: PaymentFrequency,
    #[serde(default)]
    pub custom_days: BTreeSet<u8>,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default)]
    pub taxed: bool,
    #[serde(default)]
    pub tax_ndfl: bool,
    #[serde(default)]
    pub tax_fszn: bool,
    #[serde(default)]
    pub tax_union: bool,
}
impl Default for Payment {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            amount: String::new(),
            frequency: PaymentFrequency::Monthly,
            custom_days: BTreeSet::new(),
            enabled: true,
            taxed: false,
            tax_ndfl: false,
            tax_fszn: false,
            tax_union: false,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct DayEntry {
    /// Explicit working hours override. `None` means the hours from the weekly schedule.
    #[serde(default)]
    pub work_hours: Option<f64>,
    #[serde(default)]
    pub overtime_hours: f64,
}

/// A user-defined non-working date. `year = None` repeats every year on
/// `month`/`day`; a concrete year makes the holiday a one-off in that year.
/// Custom holidays live outside MonthData so an annual rule applies to years
/// that have no saved month record yet.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct CustomHoliday {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub year: Option<i32>,
    pub month: Month,
    pub day: u8,
    #[serde(default)]
    pub name: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
}

/// Which regular working hours a month uses for hourly-rate accounting.
///
/// `Actual` is the serde default so saved months created before this setting
/// existed keep their original calculations. Runtime code constructing a new
/// month uses `MonthData::new_month()`, which starts with the average norm.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum HoursBasis {
    #[default]
    Actual,
    Average,
}

/// Decimal places used for every terminal money, rate and hour result.
///
/// The serde default is ten-thousandths so existing installations immediately
/// use the precision requested for release 1.3.0.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Precision {
    Thousandths,
    #[default]
    TenThousandths,
    HundredThousandths,
}

impl Precision {
    pub const ALL: [Precision; 3] = [
        Precision::Thousandths,
        Precision::TenThousandths,
        Precision::HundredThousandths,
    ];

    pub fn decimals(self) -> u32 {
        match self {
            Precision::Thousandths => 3,
            Precision::TenThousandths => 4,
            Precision::HundredThousandths => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Precision::Thousandths => "Thousandths",
            Precision::TenThousandths => "Ten-thousandths",
            Precision::HundredThousandths => "Hundred-thousandths",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Precision::Thousandths => "3 decimal places · 2 387,312",
            Precision::TenThousandths => "4 decimal places · 2 387,3123",
            Precision::HundredThousandths => "5 decimal places · 2 387,31235",
        }
    }
}

impl HoursBasis {
    pub fn label(self) -> &'static str {
        match self {
            Self::Actual => "Actual month hours",
            Self::Average => "Average monthly hours",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct MonthData {
    pub base_salary: String,
    /// Legacy manually entered gross amount. Kept for reading old saved data; no longer used in calculation.
    pub gross: String,
    /// Manually entered total gross salary. It includes Base salary and Other payments.
    #[serde(default)]
    pub gross_salary: String,
    /// Desired take-home pay for one regular hour. `Some` turns Gross into a
    /// calculated field; the manual `gross_salary` above is kept for reset.
    #[serde(default)]
    pub net_hourly_target: Option<f64>,
    /// Optional user-supplied gross rate for one overtime hour, kept as raw
    /// text. Empty or a value rounding to zero means "not set".
    #[serde(default)]
    pub overtime_gross_rate: String,
    /// Legacy overtime hours text. Migrated into `days` on load.
    pub overtime_hours: String,
    pub overtime_preset: OvertimeRatePreset,
    pub overtime_custom: f64,
    pub holiday_overrides: BTreeMap<String, bool>,
    /// Monthly timesheet: explicit per-day overrides.
    #[serde(default)]
    pub days: BTreeMap<u8, DayEntry>,
    /// Other payments of this month.
    #[serde(default)]
    pub payments: Vec<Payment>,
    /// Regular-hours basis for the hourly rate and related hour statistics.
    #[serde(default)]
    pub hours_basis: HoursBasis,
    /// Opt-in automatic mode: the own overtime rate is the calculated GROSS
    /// regular hourly rate. The raw manual `overtime_gross_rate` is preserved
    /// untouched so unchecking returns to the previous manual setup.
    #[serde(default)]
    pub link_own_rate_to_hourly: bool,
}
impl MonthData {
    /// Baseline shape used for legacy data and calculation tests: actual hours.
    pub fn new_default() -> Self {
        Self {
            overtime_preset: OvertimeRatePreset::X15,
            overtime_custom: 1.5,
            ..Default::default()
        }
    }
    /// Defaults for a month the user has not created before.
    pub fn new_month() -> Self {
        Self {
            hours_basis: HoursBasis::Average,
            ..Self::new_default()
        }
    }
    pub fn has_data(&self) -> bool {
        !self.gross.trim().is_empty()
            || !self.base_salary.trim().is_empty()
            || !self.gross_salary.trim().is_empty()
            || self.net_hourly_target.is_some()
            || !self.overtime_hours.trim().is_empty()
            || self.days.values().any(|d| d.work_hours.is_some() || d.overtime_hours > 0.0)
            || !self.payments.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    English,
    Russian,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct AppState {
    pub current_year: i32,
    pub current_month: Month,
    pub months: BTreeMap<String, MonthData>,
    pub schedule: WorkSchedule,
    pub tax: TaxSettings,
    /// User-supplied average monthly norms, keyed by calendar year.
    #[serde(default)]
    pub average_norms: BTreeMap<i32, f64>,
    /// Global rounding precision for all terminal results.
    #[serde(default)]
    pub precision: Precision,
    /// Presentation-only opt-in: show monetary values to hundredths without
    /// changing `precision`, calculations or any persisted monetary inputs.
    #[serde(default)]
    pub show_money_in_hundredths: bool,
    /// Global interface language. Missing in older files, so English is the
    /// default for existing installations as well as fresh ones.
    #[serde(default)]
    pub language: Language,
    /// User-defined holidays, both one-off and annually recurring.
    #[serde(default)]
    pub custom_holidays: Vec<CustomHoliday>,
}
impl Default for AppState {
    fn default() -> Self {
        let now = chrono::Local::now();
        use chrono::Datelike;
        Self {
            current_year: now.year(),
            current_month: Month::from_index(now.month0() as u8),
            months: BTreeMap::new(),
            schedule: WorkSchedule::default(),
            tax: TaxSettings::default(),
            average_norms: BTreeMap::new(),
            precision: Precision::default(),
            show_money_in_hundredths: false,
            language: Language::English,
            custom_holidays: Vec::new(),
        }
    }
}
impl AppState {
    pub fn month_key(year: i32, month: Month) -> String {
        format!("{:04}-{:02}", year, month.index() + 1)
    }
    pub fn current_key(&self) -> String {
        Self::month_key(self.current_year, self.current_month)
    }
    pub fn current_ref(&self) -> Option<&MonthData> {
        self.months.get(&self.current_key())
    }
    pub fn current_mut(&mut self) -> &mut MonthData {
        let key = self.current_key();
        self.months.entry(key).or_insert_with(MonthData::new_month)
    }
    pub fn switch_to(&mut self, year: i32, month: Month) {
        self.current_year = year;
        self.current_month = month;
    }
    pub fn parse_key(key: &str) -> (i32, Month) {
        let (y, m) = key.split_once('-').unwrap_or(("2025", "01"));
        let y: i32 = y.parse().unwrap_or(2025);
        let m: u8 = m.parse().unwrap_or(1);
        (y, Month::from_index(m.saturating_sub(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_are_named_in_english() {
        let names: Vec<&str> = Month::ALL.iter().map(|m| m.name_en()).collect();
        assert_eq!(
            names,
            [
                "January", "February", "March", "April", "May", "June",
                "July", "August", "September", "October", "November", "December",
            ]
        );
    }

    #[test]
    fn uppercase_month_names_are_in_english() {
        let names: Vec<&str> = Month::ALL.iter().map(|m| m.name_en_upper()).collect();
        assert_eq!(
            names,
            [
                "JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE",
                "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER",
            ]
        );
    }

    #[test]
    fn tax_summary_uses_english_labels() {
        let mut tax = TaxSettings::default();
        assert_eq!(tax.summary(), "NDFL + FSZN");

        tax.union_enabled = true;
        assert_eq!(tax.summary(), "NDFL + FSZN + Trade union");

        tax.ndfl_enabled = false;
        tax.fszn_enabled = false;
        tax.union_enabled = false;
        assert_eq!(tax.summary(), "No withholdings");
    }

    #[test]
    fn manually_entered_gross_marks_month_as_having_data() {
        let mut month = MonthData::new_default();
        assert!(!month.has_data());
        month.gross_salary = "1600".into();
        assert!(month.has_data());
    }

    #[test]
    fn existing_months_use_actual_hours_and_new_months_start_with_average() {
        assert_eq!(MonthData::default().hours_basis, HoursBasis::Actual);
        assert_eq!(MonthData::new_default().hours_basis, HoursBasis::Actual);
        let new_month = MonthData::new_month();
        assert_eq!(new_month.hours_basis, HoursBasis::Average);
        assert!(!new_month.has_data(), "a mode alone must not create a history entry");
    }

    #[test]
    fn basis_labels_are_stable_and_english() {
        assert_eq!(HoursBasis::Actual.label(), "Actual month hours");
        assert_eq!(HoursBasis::Average.label(), "Average monthly hours");
    }
}
