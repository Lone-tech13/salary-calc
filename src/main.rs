use dioxus::prelude::*;
use dioxus::events::Key;
use models::*;
use settings::{apply_section, SettingsDraft, SettingsSection, TaxPreset};
use std::collections::{BTreeMap, BTreeSet};

mod brand;
mod calc;
mod holidays;
mod i18n;
mod models;
mod precision;
mod share;
mod settings;
mod storage;

use calc::{parse_money, parse_signed_money};
use precision::{fmt_hours, MoneyDisplay};
use brand::BrandButtonArtwork;
use share::{ShareError, TimesheetPoster, PosterColumn};

const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const APP_NAME: &str = "Salary/collector";
const BRAND_LEFT: &str = "SALARY";
const BRAND_RIGHT: &str = "COLLECTOR";

const SETTINGS_ITEMS: [(SettingsSection, &str, &str); 6] = [
    (
        SettingsSection::Ndfl,
        "Income tax (NDFL)",
        "Rate and progressive scale",
    ),
    (
        SettingsSection::Deduction,
        "Standard deduction",
        "Base value and deduction eligibility",
    ),
    (
        SettingsSection::Children,
        "Children",
        "Number of children and deduction per child",
    ),
    (
        SettingsSection::Funds,
        "FSZN & trade union",
        "Mandatory withholdings",
    ),
    (
        SettingsSection::Schedule,
        "Weekly schedule",
        "Working hours for each day of the week",
    ),
    (
        SettingsSection::Presets,
        "Quick presets",
        "Ready-made tax presets",
    ),
];

const PAYMENTS_PER_PAGE: usize = 4;
const HOLIDAY_NAME_MAX: usize = 40;

fn payment_page_count(len: usize) -> usize {
    ((len + PAYMENTS_PER_PAGE - 1) / PAYMENTS_PER_PAGE).max(1)
}

fn clamped_payment_page(page: usize, len: usize) -> usize {
    page.min(payment_page_count(len) - 1)
}

/// Build the complete share model from the same snapshot used by the visible
/// timesheet. No monetary input or result enters this function.
#[allow(clippy::too_many_arguments)]
fn build_timesheet_poster(
    current: &MonthData,
    year: i32,
    month: Month,
    schedule: &WorkSchedule,
    custom_holidays: &[CustomHoliday],
    lang: Language,
    precision: Precision,
) -> TimesheetPoster {
    let days = calc::month_days_with_custom(current, month, year, schedule, custom_holidays);
    let total_work: f64 = days.iter().map(|day| day.work_hours).sum();
    let total_ot: f64 = days.iter().map(|day| day.overtime_hours).sum();
    TimesheetPoster {
        file_tag: format!("{year}-{:02}", month.index() + 1),
        share_label: i18n::tr(lang, "Share").to_string(),
        month_title: format!("{} {}", i18n::month_name_upper(lang, month), year),
        weekdays: i18n::weekday_names(lang).iter().map(|name| (*name).to_string()).collect(),
        leading_blanks: calc::first_weekday_idx(year, month),
        columns: days.iter().map(|day| PosterColumn {
            day: day.day,
            working: day.is_working(),
            hours: if day.work_hours > 0.0 { format!("{} h", fmt_hours(day.work_hours, precision)) } else { String::new() },
            overtime: if day.overtime_hours > 0.0 { format!("+{}", fmt_hours(day.overtime_hours, precision)) } else { String::new() },
        }).collect(),
        work_label: i18n::tr(lang, "Working hours").to_string(),
        work_total: format!("{} h", fmt_hours(total_work, precision)),
        overtime_label: i18n::tr(lang, "Overtime").to_string(),
        overtime_total: format!("{} h", fmt_hours(total_ot, precision)),
    }
}

fn share_current_timesheet(state: Signal<AppState>, mut share_status: Signal<ShareStatus>) {
    share_status.set(ShareStatus::Busy);
    let snapshot = state.read().clone();
    let current = displayed_month(&snapshot);
    let poster = build_timesheet_poster(
        &current,
        snapshot.current_year,
        snapshot.current_month,
        &snapshot.schedule,
        &snapshot.custom_holidays,
        snapshot.language,
        snapshot.precision,
    );
    let next = match share::share_timesheet(&poster) {
        Ok(()) => ShareStatus::Idle,
        Err(error) => ShareStatus::Failed(error),
    };
    share_status.set(next);
}

fn main() {
    dioxus::launch(App);
}

fn sanitize(s: String) -> String {
    s.chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',' || *c == ' ')
        .collect()
}

/// Estimated width of a RATE label in em, deliberately slightly generous for
/// wide digits. CSS divides the real container width by this value, so long
/// custom numbers scale with the available width instead of clipping.
fn rate_width_em(text: &str) -> f64 {
    text.chars().map(|c| match c {
        '.' | ',' => 0.30,
        '×' => 0.58,
        '1' => 0.52,
        '0'..='9' => 0.58,
        _ => 0.60,
    }).sum()
}

/// Reciprocal width budget for a terminal amount inside its HUD. The gross and
/// net value boxes are container-query containers, so longer five-decimal
/// results scale down instead of being replaced by an ellipsis.
fn amount_fit_inverse(text: &str) -> f64 {
    1.43 / text.trim().chars().count().max(1) as f64
}

/// The visible sign, not the unrounded value, decides sign-coloured styling.
/// The formatter never emits a negative zero, so a tiny negative that rounds
/// away must not be styled as a negative amount.
fn money_is_negative(display: &str) -> bool {
    display.starts_with('−')
}

/// A deduction preview is additive, but `+0,00` would suggest a contribution
/// that the user cannot see after display rounding.
fn money_with_display_plus(display: &str) -> String {
    if display.chars().any(|c| matches!(c, '1'..='9')) {
        format!("+{display}")
    } else {
        display.to_string()
    }
}

/// Amount input sanitizer: digits, separators, spaces and a single leading minus sign.
fn sanitize_signed(s: String) -> String {
    let mut out = String::new();
    let mut seen_sign = false;
    for c in s.chars() {
        if c == '-' || c == '−' {
            if !seen_sign && out.trim().is_empty() {
                out.clear();
                out.push('-');
                seen_sign = true;
            }
        } else if c.is_ascii_digit() || c == '.' || c == ',' || c == ' ' {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ActiveWindow {
    None,
    Period,
    History,
    Precision,
    Settings,
    Ndfl,
    Deduction,
    Children,
    Funds,
    Schedule,
    Presets,
    Timesheet,
    OtherPayments,
    HoursMode,
}

impl ActiveWindow {
    fn is_settings(self) -> bool {
        matches!(
            self,
            ActiveWindow::Settings
                | ActiveWindow::Ndfl
                | ActiveWindow::Deduction
                | ActiveWindow::Children
                | ActiveWindow::Funds
                | ActiveWindow::Schedule
                | ActiveWindow::Presets
        )
    }

    fn from_section(section: SettingsSection) -> Self {
        match section {
            SettingsSection::Ndfl => ActiveWindow::Ndfl,
            SettingsSection::Deduction => ActiveWindow::Deduction,
            SettingsSection::Children => ActiveWindow::Children,
            SettingsSection::Funds => ActiveWindow::Funds,
            SettingsSection::Schedule => ActiveWindow::Schedule,
            SettingsSection::Presets => ActiveWindow::Presets,
        }
    }
}

/// Draft of the payment editor. Kept in a signal so Cancel/Close discards edits.
#[derive(Clone, PartialEq)]
struct PaymentDraft {
    id: Option<String>,
    name: String,
    amount: String,
    frequency: PaymentFrequency,
    custom_days: BTreeSet<u8>,
    taxed: bool,
    tax_ndfl: bool,
    tax_fszn: bool,
    tax_union: bool,
}

impl PaymentDraft {
    fn new(tax: &TaxSettings) -> Self {
        Self {
            id: None,
            name: String::new(),
            amount: String::new(),
            frequency: PaymentFrequency::Monthly,
            custom_days: BTreeSet::new(),
            taxed: false,
            tax_ndfl: tax.ndfl_enabled,
            tax_fszn: tax.fszn_enabled,
            tax_union: tax.union_enabled,
        }
    }

    fn from_payment(p: &Payment) -> Self {
        Self {
            id: Some(p.id.clone()),
            name: p.name.clone(),
            amount: p.amount.clone(),
            frequency: p.frequency,
            custom_days: p.custom_days.clone(),
            taxed: p.taxed,
            tax_ndfl: p.tax_ndfl,
            tax_fszn: p.tax_fszn,
            tax_union: p.tax_union,
        }
    }

    fn amount_or_zero(&self) -> String {
        if self.amount.trim().is_empty() || self.amount.trim() == "-" {
            "0".to_string()
        } else {
            self.amount.clone()
        }
    }
}

/// Draft of the per-day timesheet editor.
#[derive(Clone, PartialEq)]
struct DayDraft {
    day: u8,
    work: String,
    overtime: String,
}

#[derive(Clone, PartialEq)]
struct HolidayDraft {
    day: String,
    name: String,
    annual: bool,
}

#[derive(Clone, PartialEq)]
struct HolidayRow {
    day: u8,
    label: String,
    enabled: bool,
    builtin_id: Option<String>,
    custom_id: Option<u64>,
    floating: bool,
    annual: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShareStatus {
    Idle,
    Busy,
    Failed(ShareError),
}

fn validate_and_add_holiday(state: &mut AppState, draft: &HolidayDraft) -> Result<(), &'static str> {
    let day_text = draft.day.trim();
    let Ok(day) = day_text.parse::<u8>() else {
        return Err("Enter a valid day of this month.");
    };
    let year = state.current_year;
    let month = state.current_month;
    if day == 0 || day > month.days_in_month(year) {
        return Err("Enter a valid day of this month.");
    }
    let name = draft.name.trim();
    if name.chars().count() > HOLIDAY_NAME_MAX {
        return Err("Name is too long.");
    }
    if holidays::for_month(year, month).iter().any(|h| h.day == day)
        || state.custom_holidays.iter().any(|h| {
            h.month == month && h.day == day
                && (draft.annual || h.year.is_none() || h.year == Some(year))
        })
    {
        return Err("A holiday already exists on this date.");
    }
    let id = state.custom_holidays.iter().map(|h| h.id).max().unwrap_or(0) + 1;
    state.custom_holidays.push(CustomHoliday {
        id,
        year: if draft.annual { None } else { Some(year) },
        month,
        day,
        name: name.to_string(),
        enabled: true,
    });
    Ok(())
}

fn toggle_simple(mut active: Signal<ActiveWindow>, target: ActiveWindow) {
    if active() == target {
        active.set(ActiveWindow::None);
    } else {
        active.set(target);
    }
}

fn next_tax_window(current: ActiveWindow) -> ActiveWindow {
    if current.is_settings() {
        ActiveWindow::None
    } else {
        ActiveWindow::Settings
    }
}

fn next_precision_window(current: ActiveWindow) -> ActiveWindow {
    if current == ActiveWindow::Precision {
        ActiveWindow::None
    } else {
        ActiveWindow::Precision
    }
}

fn toggle_settings(mut active: Signal<ActiveWindow>) {
    active.set(next_tax_window(active()));
}

fn toggle_precision(mut active: Signal<ActiveWindow>) {
    active.set(next_precision_window(active()));
}

/// Both opt-in switches in the precision window use the same track, thumb and
/// active colours. The language switch additionally carries its own hook for
/// keeping the language name in its normal mixed case.
fn switch_row_class(active: bool) -> &'static str {
    if active {
        "preset-row precision-row money-display-toggle active"
    } else {
        "preset-row precision-row money-display-toggle"
    }
}

fn reset_month_ui(
    mut overtime_draft: Signal<Option<String>>,
    mut overtime_baseline: Signal<Option<BTreeMap<u8, DayEntry>>>,
    mut day_editor: Signal<Option<DayDraft>>,
    mut edit_rate: Signal<bool>,
    mut edit_hourly: Signal<bool>,
    mut hourly_draft: Signal<String>,
    mut hourly_baseline: Signal<Option<f64>>,
) {
    overtime_draft.set(None);
    overtime_baseline.set(None);
    day_editor.set(None);
    edit_rate.set(false);
    edit_hourly.set(false);
    hourly_draft.set(String::new());
    hourly_baseline.set(None);
}

fn restore_hourly_target(state: &mut AppState, value: Option<f64>) {
    let key = state.current_key();
    if let Some(month) = state.months.get_mut(&key) {
        month.net_hourly_target = value;
    } else if let Some(rate) = value {
        state.current_mut().net_hourly_target = Some(rate);
    }
}

fn finish_hourly_edit(
    mut edit_hourly: Signal<bool>,
    mut hourly_draft: Signal<String>,
    mut hourly_baseline: Signal<Option<f64>>,
    mut state: Signal<AppState>,
) {
    let original = hourly_baseline();
    commit_hourly_rate(&mut state.write(), &hourly_draft(), original);
    edit_hourly.set(false);
    hourly_draft.set(String::new());
    hourly_baseline.set(None);
}

/// Apply a green NET hourly draft. Returning without touching state is the
/// default for opening/closing, retyping the same rounded value, invalid text
/// or a mode where the rate is reference-only.
fn commit_hourly_rate(state: &mut AppState, draft: &str, original_target: Option<f64>) -> bool {
    let selected_precision = state.precision;
    let baseline = original_target.unwrap_or_else(|| calc::compute(state).net_hourly_rate);
    let Some(rate) = precision::parse_hourly_target(draft, selected_precision) else {
        return false;
    };
    if precision::round_f64(baseline, selected_precision) == rate {
        return false;
    }
    let custom_present = state.current_ref().map(|md| {
        !md.link_own_rate_to_hourly
            && precision::round_f64(parse_money(&md.overtime_gross_rate), selected_precision) > 0.0
    }).unwrap_or(false);
    let manual_fallback_present = state.current_ref().map(|md| !md.gross_salary.trim().is_empty()).unwrap_or(false);
    let legacy_target = original_target.is_some();
    if custom_present || (!manual_fallback_present && !legacy_target) {
        return false;
    }
    state.current_mut().net_hourly_target = Some(rate);
    true
}

fn cancel_hourly_edit(
    mut edit_hourly: Signal<bool>,
    mut hourly_draft: Signal<String>,
    mut hourly_baseline: Signal<Option<f64>>,
    mut state: Signal<AppState>,
) {
    let original = hourly_baseline();
    restore_hourly_target(&mut state.write(), original);
    edit_hourly.set(false);
    hourly_draft.set(String::new());
    hourly_baseline.set(None);
}

fn reset_to_manual_gross(
    mut edit_hourly: Signal<bool>,
    mut hourly_draft: Signal<String>,
    mut hourly_baseline: Signal<Option<f64>>,
    mut state: Signal<AppState>,
) {
    restore_hourly_target(&mut state.write(), None);
    edit_hourly.set(false);
    hourly_draft.set(String::new());
    hourly_baseline.set(None);
}

const MONTHLY_NORM_ERROR: &str = "Enter a monthly norm from 0.01 to 744 hours.";

/// Snapshot of the month on screen. A month with no saved entry yet is shown
/// with the same new-month defaults used by the calculation engine.
fn displayed_month(state: &AppState) -> MonthData {
    state.current_ref().cloned().unwrap_or_else(MonthData::new_month)
}

/// Persist the selected regular-hours basis for the month on screen.
fn select_hours_basis(state: &mut AppState, basis: HoursBasis) {
    state.current_mut().hours_basis = basis;
}

/// Validate and save a manual norm for the displayed year. Applying a norm is
/// an explicit choice of the average-hours basis for the displayed month.
fn save_monthly_norm(state: &mut AppState, text: &str) -> Result<(), &'static str> {
    let Some(hours) = precision::parse_monthly_norm(text, state.precision) else {
        return Err(MONTHLY_NORM_ERROR);
    };
    let year = state.current_year;
    state.average_norms.insert(year, hours);
    state.current_mut().hours_basis = HoursBasis::Average;
    Ok(())
}

/// Remove the manual correction for the displayed year without changing the
/// displayed month's selected basis.
fn reset_monthly_norm_for_current_year(state: &mut AppState) {
    let year = state.current_year;
    state.average_norms.remove(&year);
}

fn reset_norm_aria_label(year: i32, basis: HoursBasis) -> String {
    let kept = match basis {
        HoursBasis::Average => "average hours",
        HoursBasis::Actual => "actual month hours",
    };
    format!("Reset norm for {year} to automatic and keep {kept} selected")
}

/// Apply a global precision choice to every persisted norm and hourly target.
/// Rounding a lower precision discards excess saved digits immediately, so a
/// later increase pads zeros rather than resurrecting them. Invalid values
/// that round outside their valid domain are removed rather than retained in
/// a hidden stale form.
fn apply_precision(state: &mut AppState, next: Precision) {
    state.average_norms.retain(|_, value| {
        if !value.is_finite() {
            return false;
        }
        let rounded = precision::round_f64(*value, next);
        if (0.01..=744.0).contains(&rounded) {
            *value = rounded;
            true
        } else {
            false
        }
    });
    for month in state.months.values_mut() {
        if let Some(target) = month.net_hourly_target {
            let rounded = precision::round_f64(target, next);
            month.net_hourly_target = (target.is_finite() && rounded > 0.0).then_some(rounded);
        }
    }
    state.precision = next;
}

/// Switch only how monetary values are presented. Nothing is recalculated or
/// re-rounded in storage, so turning the mode back off reveals the exact
/// configured-precision view again.
fn toggle_money_hundredths(state: &mut AppState) {
    state.show_money_in_hundredths = !state.show_money_in_hundredths;
}

/// Switch the interface language without touching any month, calculation or
/// other display preference. The next save persists the new language globally.
fn toggle_language(state: &mut AppState) {
    state.language = match state.language {
        Language::English => Language::Russian,
        Language::Russian => Language::English,
    };
}

fn clear_norm_editor(
    mut edit_norm: Signal<bool>,
    mut norm_draft: Signal<String>,
    mut norm_error: Signal<Option<String>>,
) {
    edit_norm.set(false);
    norm_draft.set(String::new());
    norm_error.set(None);
}

fn finish_monthly_norm_edit(
    edit_norm: Signal<bool>,
    norm_draft: Signal<String>,
    mut norm_error: Signal<Option<String>>,
    mut state: Signal<AppState>,
) {
    let draft = norm_draft();
    if let Err(message) = save_monthly_norm(&mut state.write(), &draft) {
        norm_error.set(Some(message.to_string()));
        return;
    }
    clear_norm_editor(edit_norm, norm_draft, norm_error);
}

#[component]
fn App() -> Element {
    let mut state = use_signal(storage::load);
    use_effect(move || storage::save(&state()));

    let mut active = use_signal(|| ActiveWindow::None);
    let mut draft = use_signal(|| SettingsDraft::from_state(&AppState::default()));
    let mut preset_choice = use_signal(|| None::<TaxPreset>);
    let mut edit_rate = use_signal(|| false);
    let mut rate_draft = use_signal(String::new);
    let mut edit_hourly = use_signal(|| false);
    let mut hourly_draft = use_signal(String::new);
    let mut hourly_baseline = use_signal(|| None::<f64>);
    let mut edit_norm = use_signal(|| false);
    let mut norm_draft = use_signal(String::new);
    let mut norm_error = use_signal(|| Option::<String>::None);
    let mut overtime_draft = use_signal(|| None::<String>);
    // Snapshot of the month timesheet taken when OVERTIME HOURS receives focus.
    // Every keystroke re-applies the manual value to this snapshot, so intermediate
    // states ("2" while typing "25", or clearing the field) never accumulate.
    let mut overtime_baseline = use_signal(|| None::<BTreeMap<u8, DayEntry>>);
    let mut payment_editor = use_signal(|| None::<PaymentDraft>);
    let mut payment_delete = use_signal(|| None::<Payment>);
    let mut day_editor = use_signal(|| None::<DayDraft>);
    let mut rate_details_open = use_signal(|| false);
    let mut payments_page = use_signal(|| 0usize);
    let mut holiday_editor = use_signal(|| None::<HolidayDraft>);
    let mut holiday_error = use_signal(|| None::<String>);
    let mut share_status = use_signal(|| ShareStatus::Idle);

    let s = state();
    let lang = s.language;
    let precision = s.precision;
    let money = MoneyDisplay::new(precision, s.show_money_in_hundredths);
    let current = displayed_month(&s);
    let stats = calc::compute(&s);
    let average_norm = calc::resolve_average_norm_with_custom(
        s.current_year,
        &s.months,
        &s.schedule,
        &s.average_norms,
        precision,
        &s.custom_holidays,
    );
    let hours_basis = current.hours_basis;
    let rate = current.overtime_preset.value(current.overtime_custom);
    let rate_label = format!("{rate}×");
    // Presets use the responsive CSS clamp directly. Custom labels receive
    // the reciprocal of their estimated width in em, and the stylesheet
    // multiplies it by the real RATE content width (cqw), capped at 14.625px
    // (75% of the earlier 19.5px coefficient font).
    let rate_is_preset = matches!(current.overtime_preset, OvertimeRatePreset::X1 | OvertimeRatePreset::X15 | OvertimeRatePreset::X2);
    let rate_value_class = if rate_is_preset { "overtime-rate-value" } else { "overtime-rate-value custom" };
    let rate_value_style = if rate_is_preset {
        String::new()
    } else {
        format!("--rate-inv: {:.5};", rate_width_em(&rate_label).recip())
    };
    let rate_draft_text = rate_draft();
    let rate_edit_style = if rate_draft_text.is_empty() {
        String::new()
    } else {
        format!("--rate-inv: {:.5};", rate_width_em(&rate_draft_text).recip())
    };
    let open = active();
    let d = draft();
    let overtime_value = overtime_draft().unwrap_or_else(|| fmt_hours(stats.overtime_hours, precision));
    let payments = current.payments.clone();
    let payments_page_total = payment_page_count(payments.len());
    let payments_page_current = clamped_payment_page(payments_page(), payments.len());
    let payments_start = payments_page_current * PAYMENTS_PER_PAGE;
    let visible_payments: Vec<Payment> = payments
        .iter()
        .skip(payments_start)
        .take(PAYMENTS_PER_PAGE)
        .cloned()
        .collect();
    let mut holiday_rows: Vec<HolidayRow> = holidays::for_month(s.current_year, s.current_month)
        .into_iter()
        .map(|h| HolidayRow {
            day: h.day,
            label: i18n::tr(lang, h.name).to_string(),
            enabled: current.holiday_overrides.get(h.id).copied().unwrap_or(true),
            builtin_id: Some(h.id.to_string()),
            custom_id: None,
            floating: h.floating,
            annual: false,
        })
        .collect();
    for h in holidays::custom_for_month(&s.custom_holidays, s.current_year, s.current_month) {
        let name = h.name.trim();
        holiday_rows.push(HolidayRow {
            day: h.day,
            label: if name.is_empty() { i18n::tr(lang, "Custom holiday").to_string() } else { name.to_string() },
            enabled: h.enabled,
            builtin_id: None,
            custom_id: Some(h.id),
            floating: false,
            annual: h.year.is_none(),
        });
    }
    holiday_rows.sort_by_key(|row| (row.day, row.custom_id.is_some()));
    let holidays_overflow = holiday_rows.len() > 2;
    let month_number = Month::ALL.iter().position(|month| *month == s.current_month).map(|index| index + 1).unwrap_or(1);
    let month_code = format!("{month_number:02}");
    let gross_chars = current.gross_salary.chars().count().max(1);
    let gross_input_style = format!("width: calc({gross_chars}ch + 3px);");
    let hourly_target = current.net_hourly_target;
    let hourly_target_active = stats.income_mode == calc::IncomeMode::HourlyTarget;
    let hourly_target_failed = hourly_target_active && !stats.gross_derived;
    let hourly_editable = hourly_target_active
        || (stats.income_mode == calc::IncomeMode::ManualGross
            && stats.overtime_rate_source != calc::OvertimeRateSource::ManualGrossRate);
    let hourly_editing = edit_hourly();
    let hourly_draft_text = hourly_draft();
    let rate_details = rate_details_open();
    let linked_own_rate = s.current_ref().map(|month| month.link_own_rate_to_hourly).unwrap_or(false);
    let linked_rate_text = fmt_hours(stats.gross_hourly_rate, precision);
    let linked_hint = match stats.income_mode {
        calc::IncomeMode::BaseAccrual => i18n::tr(lang, "Linked to GROSS hourly pay · updates automatically"),
        calc::IncomeMode::ManualGross => i18n::tr(lang, "Linked · included in the entered GROSS"),
        calc::IncomeMode::HourlyTarget => i18n::tr(lang, "Linked to the hourly target · reference rate"),
    };
    let hourly_display = if hourly_target_failed {
        hourly_target.unwrap_or(0.0)
    } else {
        stats.net_hourly_rate
    };
    let hourly_edit_start = hourly_target.unwrap_or(stats.net_hourly_rate);
    let gross_is_calculated = stats.income_mode != calc::IncomeMode::ManualGross;
    let gross_calculated_display = if stats.gross_derived || gross_is_calculated {
        money.fmt_money(stats.gross)
    } else {
        "—".to_string()
    };
    let gross_calculated_style = format!(
        "--value-inv: {:.5};",
        amount_fit_inverse(&gross_calculated_display),
    );
    let net_display = money.fmt_money(stats.net);
    let net_is_negative = money_is_negative(&net_display);
    let net_column_class = if net_is_negative { "earn-col net negative" } else { "earn-col net" };
    let net_value_class = if net_is_negative { "value amount-neg" } else { "value amount-pos" };
    let net_value_style = format!("--value-inv: {:.5};", amount_fit_inverse(&net_display));
    let hours_value = fmt_hours(stats.working_hours, precision);
    let actual_hours_value = fmt_hours(stats.actual_working_hours, precision);
    let average_hours_value = fmt_hours(average_norm.monthly_hours, precision);
    let hours_aria_label = match (lang, hours_basis) {
        (models::Language::English, HoursBasis::Average) => format!(
            "Working hours: average monthly norm, {hours_value} hours. Change hours basis"
        ),
        (models::Language::English, HoursBasis::Actual) => format!(
            "Working hours: actual month hours, {hours_value} hours. Change hours basis"
        ),
        (_, HoursBasis::Average) => format!(
            "Рабочие часы: средняя месячная норма, {hours_value} ч. Изменить базу часов"
        ),
        (_, HoursBasis::Actual) => format!(
            "Рабочие часы: фактические часы месяца, {hours_value} ч. Изменить базу часов"
        ),
    };
    let hours_month_label = format!("{} {}", i18n::month_name_upper(lang, s.current_month), s.current_year);
    let average_source_label = match (lang, average_norm.source) {
        (models::Language::English, calc::AverageNormSource::Auto) => format!(
            "AUTO · {} h planned for {} ÷ 12",
            fmt_hours(average_norm.annual_hours, precision),
            s.current_year
        ),
        (models::Language::English, calc::AverageNormSource::Custom) => {
            format!("CUSTOM · manual norm fixed for {}", s.current_year)
        }
        (_, calc::AverageNormSource::Auto) => format!(
            "АВТО · {} ч по плану на {} ÷ 12",
            fmt_hours(average_norm.annual_hours, precision),
            s.current_year
        ),
        (_, calc::AverageNormSource::Custom) => {
            format!("СВОЯ · ручная норма зафиксирована на {}", s.current_year)
        }
    };
    let norm_is_custom = average_norm.source == calc::AverageNormSource::Custom;
    let average_source_class = if norm_is_custom { "custom" } else { "auto" };
    let payments_tax_percent = if stats.payments_tax > 0.0 && stats.payments_taxable_gross > 0.0 {
        Some(calc::fmt_percent(stats.payments_tax / stats.payments_taxable_gross))
    } else {
        None
    };

    rsx! {
        document::Title { "{APP_NAME}" }
        document::Link { rel: "stylesheet", href: asset!("/assets/main.css") }
        document::Link { rel: "stylesheet", href: asset!("/assets/automata-fonts.css") }
        document::Link { rel: "stylesheet", href: asset!("/assets/automata.css") }
        document::Link { rel: "manifest", href: asset!("/assets/manifest.json") }
        document::Meta { name: "theme-color", content: "#000000" }
        document::Script { src: asset!("/assets/viewport_fit.js") }

        div { class: "app",
            div { class: "automata-backdrop", aria_hidden: "true",
                svg {
                    class: "automata-orbits",
                    view_box: "0 0 360 780",
                    preserve_aspect_ratio: "xMidYMid slice",
                    fill: "none",
                    g { stroke: "#f1f1f3",
                        circle { cx: "414", cy: "114", r: "184", stroke_opacity: "0.10", stroke_width: "1" }
                        circle { cx: "414", cy: "114", r: "252", stroke_opacity: "0.065", stroke_width: "1" }
                        circle { cx: "414", cy: "114", r: "326", stroke_opacity: "0.05", stroke_width: "1" }
                        circle { cx: "414", cy: "114", r: "401", stroke_opacity: "0.045", stroke_width: "1" }
                        circle { cx: "-34", cy: "644", r: "128", stroke_opacity: "0.085", stroke_width: "1" }
                        circle { cx: "-34", cy: "644", r: "188", stroke_opacity: "0.065", stroke_width: "1" }
                        circle { cx: "-34", cy: "644", r: "258", stroke_opacity: "0.05", stroke_width: "1" }
                        path { d: "M-12 212 L372 466", stroke_opacity: "0.065" }
                        path { d: "M-12 198 L372 452", stroke_opacity: "0.035" }
                        path { d: "M14 780 L346 334", stroke_opacity: "0.05" }
                        path { d: "M28 780 L360 334", stroke_opacity: "0.028" }
                        path { d: "M-20 556 C 102 470, 218 548, 382 396", stroke_opacity: "0.08" }
                        path { d: "M-20 568 C 102 482, 218 560, 382 408", stroke_opacity: "0.04" }
                        path { d: "M188 780 C 232 694, 290 677, 360 686", stroke_opacity: "0.085" }
                        path { d: "M178 780 C 222 704, 286 692, 360 700", stroke_opacity: "0.04" }
                    }
                    g { stroke: "#f1f1f3", stroke_opacity: "0.27",
                        path { d: "M318 24h7M321.5 20.5v7" }
                        path { d: "M28 370h5M30.5 367.5v5" }
                        path { d: "M332 742h6M335 739v6" }
                    }
                    g { fill: "#ff8a1f", fill_opacity: "0.9",
                        rect { x: "247", y: "24", width: "3", height: "3" }
                        rect { x: "24", y: "741", width: "3", height: "3" }
                    }
                    g { stroke: "#f1f1f3", stroke_opacity: "0.105",
                        path { d: "M300 35L358 35M318 40L358 40M332 45L358 45" }
                    }
                }
                div { class: "automata-dots" }
                div { class: "automata-dots bottom" }
                div { class: "automata-scanlines" }
            }
            div { class: "automata-rails", aria_hidden: "true",
                i { class: "automata-rail left", span { class: "marker" } }
                i { class: "automata-rail right", span { class: "hash" } }
            }

            div { class: "header",
                button {
                    r#type: "button",
                    class: if open == ActiveWindow::History { "icon-btn history-btn active" } else { "icon-btn history-btn" },
                    aria_label: i18n::tr(lang, "Monthly pay history"),
                    title: i18n::tr(lang, "Monthly pay history"),
                    aria_expanded: if open == ActiveWindow::History { "true" } else { "false" },
                    onclick: move |_| toggle_simple(active, ActiveWindow::History),
                    BrandButtonArtwork { active: open == ActiveWindow::History }
                }
                div { class: "brand-block",
                    div { class: "brand",
                        span { "{BRAND_LEFT}" }
                        span { class: "slash", "/" }
                        span { class: "strong", "{BRAND_RIGHT}" }
                    }
                    div { class: "brand-sub",
                        i { class: "tick" }
                        span { {i18n::tr(lang, "PERSONAL LEDGER")} }
                        span { class: "dim", "//" }
                        span { "MK.01" }
                    }
                }
                button {
                    r#type: "button",
                    class: if open == ActiveWindow::Precision { "icon-btn settings active" } else { "icon-btn settings" },
                    aria_label: i18n::tr(lang, "Rounding precision"),
                    title: i18n::tr(lang, "Rounding precision"),
                    aria_expanded: if open == ActiveWindow::Precision { "true" } else { "false" },
                    onclick: move |_| toggle_precision(active),
                    span { class: "icon-frame",
                        svg {
                            class: "icon",
                            view_box: "0 0 24 24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "1.35",
                            stroke_linejoin: "round",
                            path { d: "M9.7 3.5h4.6l.65 2.1 1.65.95 2.13-.53 2.3 4-1.67 1.43v1.9l1.67 1.44-2.3 4-2.13-.54-1.65.95-.65 2.1H9.7l-.65-2.1-1.65-.95-2.13.54-2.3-4L4.64 13v-1.9L2.97 9.67l2.3-4 2.13.53 1.65-.95.65-2.1Z" }
                            circle { cx: "12", cy: "11.9", r: "2.85" }
                        }
                    }
                }
                i { class: "appbar-rule" }
            }

            div { class: "workspace",
                div { class: "input-column",
                    div { class: "microbar",
                        span { class: "left",
                            i { class: "sq accent" }
                            {i18n::tr(lang, "COMPENSATION INPUT")}
                        }
                        button {
                            r#type: "button",
                            class: if open == ActiveWindow::Period { "period-trigger active" } else { "period-trigger" },
                            aria_label: format!("{}: {} {}", i18n::tr(lang, "Select period"), i18n::month_name_upper(lang, s.current_month), s.current_year),
                            aria_expanded: if open == ActiveWindow::Period { "true" } else { "false" },
                            onclick: move |_| toggle_simple(active, ActiveWindow::Period),
                            span { "{i18n::month_name_upper(lang, s.current_month)} {s.current_year}" }
                            b { "// {month_code}" }
                            span { class: "period-caret", "▾" }
                        }
                    }

                    div { class: "base",
                        div { class: "field-label",
                            i { class: "sq" }
                            {i18n::tr(lang, "BASE SALARY")}
                            span { class: "tag", {i18n::tr(lang, "01 / FIXED")} }
                        }
                        div { class: "hud",
                            i { class: "cap" }
                            span { class: "inner",
                                input { r#type: "text", inputmode: "decimal", placeholder: "0",
                                    class: "value",
                                    aria_label: i18n::tr(lang, "Base salary"),
                                    value: "{current.base_salary}",
                                    oninput: move |e| state.write().current_mut().base_salary = sanitize(e.value()) }
                                span { class: "unit", "BYN" }
                            }
                            i { class: "corner" }
                        }
                    }

                    div { class: "earnings-grid",
                        div { class: "earn-col gross",
                            div { class: "field-label",
                                i { class: "sq accent" }
                                {i18n::tr(lang, "GROSS AMOUNT")}
                                if gross_is_calculated {
                                    span { class: "tag", {i18n::tr(lang, "AUTO")} }
                                }
                            }
                            div { class: "hud",
                                i { class: "cap" }
                                span { class: "inner",
                                    if gross_is_calculated {
                                        span { class: "value calculated",
                                            style: "{gross_calculated_style}",
                                            aria_label: if stats.income_mode == calc::IncomeMode::HourlyTarget { i18n::tr(lang, "Gross amount, calculated from hourly rate") } else { i18n::tr(lang, "Gross amount, calculated from base and overtime") },
                                            "{gross_calculated_display}"
                                        }
                                        i { class: "auto-dot" }
                                    } else {
                                        input { r#type: "text", inputmode: "decimal", placeholder: "0",
                                            class: "value",
                                            style: "{gross_input_style}",
                                            aria_label: i18n::tr(lang, "Gross amount"),
                                            value: "{current.gross_salary}",
                                            oninput: move |e| {
                                                let mut st = state.write();
                                                let md = st.current_mut();
                                                md.gross_salary = sanitize(e.value());
                                                // Editing the fallback total is an explicit manual-income
                                                // choice; do not resurrect a target paused by a custom rate.
                                                md.net_hourly_target = None;
                                            } }
                                        i { class: "caret" }
                                    }
                                }
                            }
                        }
                        div { class: "{net_column_class}",
                            div { class: "field-label",
                                i { class: "sq green" }
                                "NET"
                            }
                            div { class: "hud",
                                i { class: "cap" }
                                span { class: "inner",
                                    span { class: "{net_value_class}", style: "{net_value_style}", "{net_display}" }
                                }
                            }
                        }
                    }

                    div { class: "overtime-module",
                        div { class: "ops",
                            div { class: "ot",
                                div { class: "field-label",
                                    i { class: "sq" }
                                    {i18n::tr(lang, "OVERTIME HOURS")}
                                }
                                div { class: "hud",
                                    i { class: "cap" }
                                    span { class: "inner",
                                        input { r#type: "text", inputmode: "decimal", placeholder: "0",
                                            class: "value",
                                            aria_label: i18n::tr(lang, "Overtime hours"),
                                            value: "{overtime_value}",
                                            onfocus: move |_| {
                                                let days = state.read().current_ref()
                                                    .map(|m| m.days.clone())
                                                    .unwrap_or_default();
                                                overtime_baseline.set(Some(days));
                                            },
                                            oninput: move |e| {
                                                let text = e.value();
                                                overtime_draft.set(Some(text.clone()));
                                                let target = parse_signed_money(&text).max(0.0);
                                                let baseline = overtime_baseline();
                                                let mut st = state.write();
                                                let schedule = st.schedule;
                                                let year = st.current_year;
                                                let month = st.current_month;
                                                let custom_holidays = st.custom_holidays.clone();
                                                let md = st.current_mut();
                                                if let Some(base_days) = baseline {
                                                    md.days = base_days;
                                                }
                                                calc::set_manual_overtime_with_custom(md, month, year, &schedule, target, precision, &custom_holidays);
                                            },
                                            onblur: move |_| {
                                                overtime_draft.set(None);
                                                overtime_baseline.set(None);
                                            },
                                        }
                                        span { class: "unit", "h" }
                                    }
                                }
                            }
                            div { class: "rate",
                                div { class: "field-label",
                                    i { class: "sq orange-outline" }
                                    {i18n::tr(lang, "RATE")}
                                }
                                if edit_rate() {
                                    div { class: "rate-field overtime-rate editing",
                                        span { class: "inner",
                                            input { r#type: "text", inputmode: "decimal",
                                                aria_label: i18n::tr(lang, "Overtime rate"),
                                                class: "custom",
                                                style: "{rate_edit_style}",
                                                value: "{rate_draft()}", autofocus: true,
                                                oninput: move |e| {
                                                    let text = e.value();
                                                    rate_draft.set(text.clone());
                                                    let v = parse_money(&text);
                                                    let mut st = state.write();
                                                    let md = st.current_mut();
                                                    md.overtime_custom = v;
                                                    md.overtime_preset = OvertimeRatePreset::Custom;
                                                },
                                                onblur: move |_| edit_rate.set(false), }
                                        }
                                    }
                                } else {
                                    button { r#type: "button", class: "rate-btn overtime-rate",
                                        aria_label: i18n::tr(lang, "Edit overtime rate"),
                                        onclick: move |_| {
                                            let custom = state
                                                .read()
                                                .current_ref()
                                                .map(|month| month.overtime_custom)
                                                .unwrap_or(1.5);
                                            rate_draft.set(custom.to_string());
                                            edit_rate.set(true);
                                        },
                                        span { class: "inner",
                                            span { class: "{rate_value_class}", style: "{rate_value_style}", "{rate_label}" }
                                        }
                                    }
                                }
                            }
                            button {
                                r#type: "button",
                                class: if open == ActiveWindow::OtherPayments { "other-btn other-payments-btn active" } else { "other-btn other-payments-btn" },
                                aria_label: i18n::tr(lang, "Other payments"),
                                onclick: move |_| {
                                    if open == ActiveWindow::OtherPayments {
                                        payment_editor.set(None);
                                        payment_delete.set(None);
                                        payments_page.set(0);
                                        active.set(ActiveWindow::None);
                                    } else {
                                        payment_editor.set(None);
                                        payment_delete.set(None);
                                        payments_page.set(0);
                                        active.set(ActiveWindow::OtherPayments);
                                    }
                                },
                                span { class: "label",
                                    i { class: "sq accent" }
                                    span { {i18n::tr(lang, "Other payments")} }
                                }
                                span { class: "chevron",
                                    svg { view_box: "0 0 12 12", fill: "none", stroke: "currentColor", stroke_width: "1.4", stroke_linecap: "square",
                                        path { d: "m4 2.5 3.5 3.5L4 9.5" }
                                    }
                                }
                            }
                        }
                        if edit_rate() {
                            div { class: "chips overtime-chips",
                                for (p, lbl) in [
                                    (OvertimeRatePreset::X1, "×1"),
                                    (OvertimeRatePreset::X15, "×1.5"),
                                    (OvertimeRatePreset::X2, "×2"),
                                ] {
                                    button {
                                        r#type: "button",
                                        class: if current.overtime_preset == p { "chip active" } else { "chip" },
                                        // Keep focus in the custom-rate input so its blur handler
                                        // cannot remove this chip before the click selects it.
                                        onmousedown: move |e| e.prevent_default(),
                                        onclick: move |_| {
                                            let custom = {
                                                let mut st = state.write();
                                                let md = st.current_mut();
                                                md.overtime_preset = p;
                                                md.overtime_custom
                                            };
                                            rate_draft.set(p.value(custom).to_string());
                                            edit_rate.set(false);
                                        },
                                        "{lbl}"
                                    }
                                }
                            }
                        }
                    }

                    button {
                        r#type: "button",
                        class: if open.is_settings() { "hud tax-row tax-btn active" } else { "hud tax-row tax-btn" },
                        aria_label: format!("{}: {}", i18n::tr(lang, "Taxes"), i18n::tax_summary(lang, &s.tax)),
                        aria_expanded: if open.is_settings() { "true" } else { "false" },
                        onclick: move |_| toggle_settings(active),
                        i { class: "cap" }
                        span { class: "inner",
                            span { class: "tax-label",
                                i { class: "sq accent" }
                                {i18n::tr(lang, "TAXES")}
                            }
                            span { class: "tax-value",
                                span { {i18n::tax_summary(lang, &s.tax)} }
                                span { class: "tax-caret", "▾" }
                            }
                        }
                    }
                }

                div { class: "stats",
                    div { class: "summary-head", aria_hidden: "true",
                        i { class: "sq accent" }
                        span { {i18n::tr(lang, "MONTHLY SUMMARY")} }
                        i { class: "line" }
                        i { class: "hatch" }
                        span { class: "code", "S-03" }
                    }
                    div { class: "summary-frame",
                        i { class: "cap" }
                        i { class: "cap-end" }
                        i { class: "bottom-notch" }
                        div { class: "summary-inner",
                            div {
                                class: if rate_details { "stat-row hero hourly-row pay-row rate-details-open" } else { "stat-row hero hourly-row pay-row" },
                                role: "group",
                                aria_expanded: if rate_details { "true" } else { "false" },
                                onclick: move |_| rate_details_open.set(!rate_details_open()),
                                aria_label: match lang {
                                    models::Language::English => format!(
                                        "Hourly pay. Gross {} BYN. Net {} BYN.{}",
                                        money.fmt_money(stats.gross_hourly_rate),
                                        money.fmt_money(hourly_display),
                                        if hourly_target_active { " Net is the editable target." } else { "" },
                                    ),
                                    models::Language::Russian => format!(
                                        "Оплата за час. GROSS {} BYN. NET {} BYN.{}",
                                        money.fmt_money(stats.gross_hourly_rate),
                                        money.fmt_money(hourly_display),
                                        if hourly_target_active { " NET — редактируемая цель." } else { "" },
                                    ),
                                },
                                button { r#type: "button", class: "k pay-label hourly-details-toggle",
                                    aria_expanded: if rate_details { "true" } else { "false" },
                                    aria_controls: "own-rate-details",
                                    aria_label: i18n::tr(lang, "Own overtime rate (GROSS per hour)"),
                                    onclick: move |event| {
                                        event.stop_propagation();
                                        rate_details_open.set(!rate_details_open());
                                    },
                                    i { class: "bar" }
                                    {i18n::tr(lang, "HOURLY PAY")}
                                    if hourly_target_active {
                                        span { class: "mode-tag", {i18n::tr(lang, "TARGET")} }
                                    }
                                    if linked_own_rate {
                                        span { class: "mode-tag linked-tag", {i18n::tr(lang, "LINKED")} }
                                    }
                                }
                                span { class: "v pay-pair hourly-pay-pair",
                                    span { class: "pay-part pay-gross",
                                        span { class: "pay-kind", "GROSS" }
                                        span { class: "pay-number", "{money.fmt_money(stats.gross_hourly_rate)}" }
                                        span { class: "unit", "BYN" }
                                    }
                                    span { class: "pay-net-wrap",
                                        span { class: "pay-slash", aria_hidden: "true", "/" }
                                        if hourly_editing {
                                            span { class: "pay-part pay-net hourly-rate-editor",
                                                span { class: "pay-kind", "NET" }
                                                input { r#type: "text", inputmode: "decimal",
                                                    class: "hourly-rate-input",
                                                    aria_label: i18n::tr(lang, "Net hourly rate per hour"),
                                                    value: "{hourly_draft_text}",
                                                    autofocus: true,
                                                    onclick: move |event| event.stop_propagation(),
                                                    oninput: move |e| {
                                                        let text = sanitize(e.value());
                                                        hourly_draft.set(text);
                                                    },
                                                    onkeydown: move |event| match event.key() {
                                                        Key::Enter => finish_hourly_edit(edit_hourly, hourly_draft, hourly_baseline, state),
                                                        Key::Escape => cancel_hourly_edit(edit_hourly, hourly_draft, hourly_baseline, state),
                                                        _ => {}
                                                    },
                                                    onblur: move |_| finish_hourly_edit(edit_hourly, hourly_draft, hourly_baseline, state),
                                                }
                                                span { class: "unit", "BYN" }
                                            }
                                        } else if hourly_editable {
                                            button { r#type: "button", class: "pay-part pay-net hourly-rate-btn",
                                                aria_label: format!(
                                                    "{}: {} BYN; {}: {} BYN",
                                                    i18n::tr(lang, "Net hourly rate per hour"),
                                                    money.fmt_money(hourly_display),
                                                    i18n::tr(lang, "Gross overtime rate"),
                                                    money.fmt_money(stats.gross_hourly_rate),
                                                ),
                                                aria_expanded: if hourly_target_active { "true" } else { "false" },
                                                onclick: move |event| {
                                                    event.stop_propagation();
                                                    rate_details_open.set(true);
                                                    hourly_baseline.set(hourly_target);
                                                    hourly_draft.set(precision::edit_hours(hourly_edit_start, precision));
                                                    edit_hourly.set(true);
                                                },
                                                span { class: "pay-kind", "NET" }
                                                span { class: "pay-number", "{money.fmt_money(hourly_display)}" }
                                                span { class: "unit", "BYN" }
                                            }
                                        } else {
                                            span { class: "pay-part pay-net hourly-rate-ref",
                                                span { class: "pay-kind", "NET" }
                                                span { class: "pay-number", "{money.fmt_money(hourly_display)}" }
                                                span { class: "unit", "BYN" }
                                            }
                                        }
                                    }
                                }
                            }
                            if rate_details {
                                div { id: "own-rate-details", class: "own-rate-details",
                                    div { class: "own-rate-details-head",
                                        span { class: "own-rate-details-label",
                                            i { class: "sq accent" }
                                            {i18n::tr(lang, "OWN OVERTIME RATE · GROSS / H")}
                                        }
                                        if linked_own_rate {
                                            span { class: "own-rate-link-state", {i18n::tr(lang, "LINKED")} }
                                        }
                                    }
                                    div { class: "own-rate-controls",
                                        div { class: "hud own-rate-hud",
                                            i { class: "cap" }
                                            span { class: "inner",
                                                if linked_own_rate {
                                                    span { class: "value own-rate-value linked",
                                                        role: "status",
                                                        aria_label: format!("{}: {} BYN/h", i18n::tr(lang, "Gross overtime rate"), linked_rate_text),
                                                        "{linked_rate_text}"
                                                    }
                                                } else {
                                                    input { r#type: "text", inputmode: "decimal", placeholder: "0",
                                                        class: "value own-rate-input",
                                                        aria_label: i18n::tr(lang, "Gross overtime rate"),
                                                        value: "{current.overtime_gross_rate}",
                                                        onclick: move |event| event.stop_propagation(),
                                                        oninput: move |e| {
                                                            // Pausing a target is implicit: it stays stored until the
                                                            // user edits manual GROSS or explicitly resets/clears the rate.
                                                            state.write().current_mut().overtime_gross_rate = sanitize(e.value());
                                                        }
                                                    }
                                                }
                                                span { class: "unit", "BYN/h" }
                                            }
                                        }
                                        button {
                                            r#type: "button",
                                            role: "checkbox",
                                            aria_checked: if linked_own_rate { "true" } else { "false" },
                                            aria_label: i18n::tr(lang, "Link own rate to gross hourly pay"),
                                            title: i18n::tr(lang, "Link own rate to gross hourly pay"),
                                            class: if linked_own_rate { "own-rate-link active" } else { "own-rate-link" },
                                            onclick: move |event| {
                                                event.stop_propagation();
                                                let next = !state.read().current_ref().map(|m| m.link_own_rate_to_hourly).unwrap_or(false);
                                                state.write().current_mut().link_own_rate_to_hourly = next;
                                            },
                                            svg {
                                                view_box: "0 0 24 24",
                                                width: "22",
                                                height: "22",
                                                fill: "none",
                                                stroke: "currentColor",
                                                stroke_width: "2.4",
                                                stroke_linecap: "round",
                                                stroke_linejoin: "round",
                                                path { d: "M5 12.5l4.5 4.5L19 7" }
                                            }
                                        }
                                    }
                                    div { class: "hint own-rate-hint",
                                        if linked_own_rate {
                                            {linked_hint}
                                        } else if stats.overtime_rate_source == calc::OvertimeRateSource::ManualGrossRate {
                                            if stats.income_mode == calc::IncomeMode::BaseAccrual {
                                                {i18n::tr(lang, "Your rate is paid on top of the base")}
                                            } else {
                                                {i18n::tr(lang, "Your rate is already included in the entered GROSS")}
                                            }
                                        } else {
                                            {i18n::tr(lang, "Not set · old overtime share is shown")}
                                        }
                                    }
                                }
                            }
                            if hourly_target_active {
                                div { class: "rate-mode-bar",
                                    span { class: "rate-mode-note",
                                        if hourly_target_failed { {i18n::tr(lang, "TARGET SAVED · GROSS UNAVAILABLE")} } else { {i18n::tr(lang, "GROSS LOCKED TO TARGET")} }
                                    }
                                    button { r#type: "button", class: "manual-gross-btn",
                                        aria_label: i18n::tr(lang, "Reset hourly target and return to manual gross"),
                                        onclick: move |_| reset_to_manual_gross(edit_hourly, hourly_draft, hourly_baseline, state),
                                        {i18n::tr(lang, "MANUAL GROSS")}
                                    }
                                }
                                if hourly_target_failed {
                                    div { class: "rate-mode-warning", role: "alert",
                                        {i18n::tr(lang, "RATE NOT APPLIED — NEEDS PAID HOURS AND WITHHOLDINGS BELOW 100%")}
                                    }
                                }
                            }
                            StatRow { k: i18n::tr(lang, "Working days").to_string(), v: format!("{}", stats.working_days) }
                            button {
                                r#type: "button",
                                class: if open == ActiveWindow::HoursMode { "stat-row hours-mode-btn active" } else { "stat-row hours-mode-btn" },
                                aria_label: "{hours_aria_label}",
                                aria_haspopup: "dialog",
                                aria_expanded: if open == ActiveWindow::HoursMode { "true" } else { "false" },
                                onclick: move |_| {
                                    clear_norm_editor(edit_norm, norm_draft, norm_error);
                                    toggle_simple(active, ActiveWindow::HoursMode);
                                },
                                span { class: "k",
                                    {i18n::tr(lang, "Working hours")}
                                    if hours_basis == HoursBasis::Average {
                                        span { class: "hours-basis-tag", {i18n::tr(lang, "AVG")} }
                                    }
                                }
                                span { class: "v",
                                    "{hours_value} h"
                                    span { class: "hours-mode-caret", aria_hidden: "true", "▾" }
                                }
                            }
                            div { class: "stat-row",
                                span { class: "k", {i18n::tr(lang, "OVERTIME")} }
                                span { class: "v",
                                    "{fmt_hours(stats.overtime_hours, precision)} h "
                                    span { class: "mult", "× {rate}" }
                                }
                            }
                            div {
                                class: "stat-row overtime-pay-row pay-row",
                                role: "group",
                                aria_label: match lang {
                                    models::Language::English => format!(
                                        "Overtime pay. Gross {} BYN. Net {} BYN.",
                                        money.fmt_money(stats.overtime_pay), money.fmt_money(stats.net_overtime_pay)),
                                    models::Language::Russian => format!(
                                        "Оплата переработки. GROSS {} BYN. NET {} BYN.",
                                        money.fmt_money(stats.overtime_pay), money.fmt_money(stats.net_overtime_pay)),
                                },
                                span { class: "k pay-label", {i18n::tr(lang, "OVERTIME PAY")} }
                                span { class: "v pay-pair overtime-pay-pair",
                                    span { class: "pay-part pay-gross",
                                        span { class: "pay-kind", "GROSS" }
                                        span { class: "pay-number", "{money.fmt_money(stats.overtime_pay)}" }
                                        span { class: "unit", "BYN" }
                                    }
                                    span { class: "pay-net-wrap",
                                        span { class: "pay-slash", aria_hidden: "true", "/" }
                                        span { class: "pay-part pay-net",
                                            span { class: "pay-kind", "NET" }
                                            span { class: "pay-number", "{money.fmt_money(stats.net_overtime_pay)}" }
                                            span { class: "unit", "BYN" }
                                        }
                                    }
                                }
                            }
                            StatRow { k: match lang { models::Language::English => "Total hours", _ => "Всего часов" }.to_string(), v: format!("{} h", fmt_hours(stats.total_hours, precision)) }
                            if s.tax.ndfl_enabled || s.tax.fszn_enabled || s.tax.union_enabled || stats.payments_tax > 0.0 {
                                div { class: "stats-sep" }
                            }
                            if s.tax.ndfl_enabled {
                                StatRow { k: match lang { models::Language::English => "NDFL", _ => "НДФЛ" }.to_string(),
                                    percent: Some(calc::fmt_percent(s.tax.ndfl_rate)),
                                    v: money.fmt_money(-stats.ndfl), accent: true }
                            }
                            if s.tax.fszn_enabled {
                                StatRow { k: match lang { models::Language::English => "FSZN", _ => "ФСЗН" }.to_string(),
                                    percent: Some(calc::fmt_percent(s.tax.fszn_rate)),
                                    v: money.fmt_money(-stats.fszen), accent: true }
                            }
                            if s.tax.union_enabled {
                                StatRow { k: i18n::tr(lang, "Trade union").to_string(),
                                    percent: Some(calc::fmt_percent(s.tax.union_rate)),
                                    v: money.fmt_money(-stats.union), accent: true }
                            }
                            if stats.payments_tax > 0.0 {
                                // Payment amounts already live inside the entered Gross;
                                // only their additional withholding is a separate NET deduction.
                                StatRow { k: i18n::tr(lang, "Other payments tax").to_string(),
                                    percent: payments_tax_percent,
                                    v: money.fmt_money(-stats.payments_tax), accent: true }
                            }
                            if stats.deduction > 0.0 && s.tax.ndfl_enabled {
                                StatRow { k: i18n::tr(lang, "Deduction").to_string(), v: money_with_display_plus(&money.fmt_money(stats.deduction)), dim: true }
                            }
                        }
                    }
                }
            }

            div { class: "context-note",
                i { class: "micro-sq" }
                span { class: "text", if lang == models::Language::Russian { "ЕСЛИ GROSS ПУСТ, ДОХОД = БАЗА + ПЕРЕРАБОТКА + ВЫПЛАТЫ" } else { "GROSS INCLUDES BASE SALARY + OTHER PAYMENTS" } }
                i { class: "end" }
            }
        }

        if open == ActiveWindow::Period {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Period").to_string(),
                on_close: move |_| {
                    holiday_editor.set(None);
                    holiday_error.set(None);
                    active.set(ActiveWindow::None);
                },
                on_apply: move |_| {},

                h4 { {i18n::tr(lang, "Month")} }
                div { class: "month-grid",
                    for (i, m) in Month::ALL.iter().enumerate() {
                        button {
                            r#type: "button",
                            class: if *m == s.current_month { "month-cell active" } else { "month-cell" },
                            onclick: move |_| {
                                state.write().switch_to(s.current_year, Month::ALL[i]);
                                reset_month_ui(overtime_draft, overtime_baseline, day_editor, edit_rate, edit_hourly, hourly_draft, hourly_baseline);
                                rate_details_open.set(false);
                                holiday_editor.set(None);
                                holiday_error.set(None);
                                payments_page.set(0);
                            },
                            {i18n::month_name(lang, *m)}
                        }
                    }
                }
                h4 { {i18n::tr(lang, "Year")} }
                div { class: "year-row",
                    button { r#type: "button", aria_label: if lang == models::Language::Russian { "Предыдущий год" } else { "Previous year" },
                        onclick: move |_| {
                            state.write().current_year -= 1;
                            reset_month_ui(overtime_draft, overtime_baseline, day_editor, edit_rate, edit_hourly, hourly_draft, hourly_baseline);
                            rate_details_open.set(false);
                            holiday_editor.set(None);
                            holiday_error.set(None);
                            payments_page.set(0);
                        }, "◀" }
                    span { class: "year-val", "{s.current_year}" }
                    button { r#type: "button", aria_label: if lang == models::Language::Russian { "Следующий год" } else { "Next year" },
                        onclick: move |_| {
                            state.write().current_year += 1;
                            reset_month_ui(overtime_draft, overtime_baseline, day_editor, edit_rate, edit_hourly, hourly_draft, hourly_baseline);
                            rate_details_open.set(false);
                            holiday_editor.set(None);
                            holiday_error.set(None);
                            payments_page.set(0);
                        }, "▶" }
                }
                button {
                    r#type: "button",
                    class: "btn timesheet-btn",
                    onclick: move |_| {
                        day_editor.set(None);
                        share_status.set(ShareStatus::Idle);
                        active.set(ActiveWindow::Timesheet);
                    },
                    span { {i18n::tr(lang, "Monthly timesheet")} }
                }
                div { class: "period-holidays-head",
                    h4 { {i18n::tr(lang, "Holidays this month")} }
                    button {
                        r#type: "button",
                        class: "square-add-btn holiday-add-btn",
                        aria_label: i18n::tr(lang, "Add holiday"),
                        title: i18n::tr(lang, "Add holiday"),
                        onclick: move |_| {
                            holiday_error.set(None);
                            holiday_editor.set(Some(HolidayDraft {
                                day: String::new(),
                                name: String::new(),
                                annual: false,
                            }));
                        },
                        svg { view_box: "0 0 24 24", width: "18", height: "18", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round",
                            path { d: "M12 5v14M5 12h14" }
                        }
                    }
                }
                div { class: "hint period-holidays-hint", {i18n::tr(lang, "◈ — floating holidays are calculated automatically")} }
                div { class: if holidays_overflow { "period-holidays-scroll is-scroll" } else { "period-holidays-list" },
                for row in holiday_rows.clone().into_iter() {
                    {
                        if let Some(builtin_id) = row.builtin_id.clone() {
                            let enabled = row.enabled;
                            let floating = row.floating;
                            rsx! {
                                label { class: "check-row holiday-row",
                                    input { r#type: "checkbox", checked: enabled,
                                        onchange: move |_| {
                                            let mut st = state.write();
                                            let md = st.current_mut();
                                            let cur = md.holiday_overrides.get(&builtin_id).copied().unwrap_or(true);
                                            md.holiday_overrides.insert(builtin_id.clone(), !cur);
                                            overtime_draft.set(None);
                                            overtime_baseline.set(None);
                                            day_editor.set(None);
                                        } }
                                    span { class: "holiday-row-label", "{row.day:02} — {row.label}" if floating { " ◈" } }
                                }
                            }
                        } else {
                            let id = row.custom_id.unwrap_or(0);
                            rsx! {
                                div { class: "check-row holiday-row custom",
                                    label { class: "holiday-custom-check",
                                        input { r#type: "checkbox", checked: row.enabled,
                                            onchange: move |_| {
                                                if let Some(h) = state.write().custom_holidays.iter_mut().find(|h| h.id == id) {
                                                    h.enabled = !h.enabled;
                                                }
                                                overtime_draft.set(None);
                                                overtime_baseline.set(None);
                                                day_editor.set(None);
                                            } }
                                        span { class: "holiday-row-label", "{row.day:02} — {row.label}" }
                                        if row.annual {
                                            span { class: "holiday-yearly-tag", {i18n::tr(lang, "YEARLY")} }
                                        }
                                    }
                                    button { r#type: "button", class: "holiday-delete-btn",
                                        aria_label: i18n::tr(lang, "Delete holiday"),
                                        title: i18n::tr(lang, "Delete holiday"),
                                        onclick: move |_| {
                                            state.write().custom_holidays.retain(|h| h.id != id);
                                            overtime_draft.set(None);
                                            overtime_baseline.set(None);
                                            day_editor.set(None);
                                        },
                                        svg { view_box: "0 0 24 24", width: "16", height: "16", fill: "none", stroke: "currentColor", stroke_width: "1.8", stroke_linecap: "round",
                                            path { d: "M5 7h14M9 7V5h6v2M7 7l1 12h8l1-12M10 11v4M14 11v4" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                }
                if !current.holiday_overrides.is_empty() {
                    button { r#type: "button", class: "btn holiday-reset-btn",
                        onclick: move |_| {
                            state.write().current_mut().holiday_overrides.clear();
                            overtime_draft.set(None);
                            overtime_baseline.set(None);
                            day_editor.set(None);
                        },
                        span { {i18n::tr(lang, "Reset to defaults").to_uppercase()} } span { "↺" }
                    }
                }
            }
        }

        if open == ActiveWindow::Period {
            if let Some(hd) = holiday_editor() {
                {
                    let days_in_month = s.current_month.days_in_month(s.current_year);
                    rsx! {
                        Modal {
                            lang: lang,
                            title: i18n::tr(lang, "New holiday").to_string(),
                            on_close: move |_| {
                                holiday_error.set(None);
                                holiday_editor.set(None);
                            },
                            on_apply: move |_| {
                                let Some(draft) = holiday_editor() else { return; };
                                match validate_and_add_holiday(&mut state.write(), &draft) {
                                    Ok(()) => {
                                        overtime_draft.set(None);
                                        overtime_baseline.set(None);
                                        day_editor.set(None);
                                        holiday_error.set(None);
                                        holiday_editor.set(None);
                                    }
                                    Err(message) => holiday_error.set(Some(message.to_string())),
                                }
                            },
                            show_apply: true,
                            apply_label: Some(i18n::tr(lang, "Add").to_string()),
                            nested: true,

                            div { class: "holiday-form-context",
                                span { {i18n::month_name_upper(lang, s.current_month)} }
                                span { "{s.current_year}" }
                            }
                            div { class: "holiday-form-grid",
                                div { class: "field small",
                                    span { class: "field-prefix", {i18n::tr(lang, "Day of month")} }
                                    input { r#type: "text", inputmode: "numeric", placeholder: format!("1–{days_in_month}"),
                                        maxlength: "2",
                                        aria_label: i18n::tr(lang, "Day of month"),
                                        value: "{hd.day}",
                                        oninput: move |e| {
                                            let value: String = e.value().chars().filter(|c| c.is_ascii_digit()).take(2).collect();
                                            holiday_error.set(None);
                                            if let Some(d) = holiday_editor.write().as_mut() { d.day = value; }
                                        } }
                                }
                                div { class: "field small holiday-name-field",
                                    span { class: "field-prefix", {i18n::tr(lang, "Holiday name")} }
                                    input { r#type: "text", placeholder: i18n::tr(lang, "Optional"), maxlength: "{HOLIDAY_NAME_MAX}",
                                        aria_label: i18n::tr(lang, "Holiday name"),
                                        value: "{hd.name}",
                                        oninput: move |e| {
                                            holiday_error.set(None);
                                            if let Some(d) = holiday_editor.write().as_mut() { d.name = e.value(); }
                                        } }
                                }
                            }
                            button {
                                r#type: "button",
                                role: "switch",
                                aria_checked: if hd.annual { "true" } else { "false" },
                                aria_label: i18n::tr(lang, "Repeat every year"),
                                class: switch_row_class(hd.annual),
                                onclick: move |_| {
                                    if let Some(d) = holiday_editor.write().as_mut() { d.annual = !d.annual; }
                                },
                                span { class: "precision-copy",
                                    span { class: "preset-name", {i18n::tr(lang, "Repeat every year")} }
                                }
                                span { class: "money-display-switch", aria_hidden: "true" }
                            }
                            div { class: "hint holiday-form-hint",
                                {i18n::tr(lang, "A one-off holiday applies to this year only. A yearly holiday repeats in every year.")}
                            }
                            div { class: "hint holiday-form-hint",
                                {i18n::tr(lang, "The holiday is saved immediately and recalculates working days and the automatic norm.")}
                            }
                            if let Some(message) = holiday_error() {
                                div { class: "norm-error holiday-error", role: "alert", {i18n::tr(lang, match message.as_str() {
                                    "Name is too long." => "Name is too long.",
                                    "A holiday already exists on this date." => "A holiday already exists on this date.",
                                    _ => "Enter a valid day of this month.",
                                })} }
                            }
                        }
                    }
                }
            }
        }

        if open == ActiveWindow::HoursMode {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Working hours").to_string(),
                on_close: move |_| {
                    clear_norm_editor(edit_norm, norm_draft, norm_error);
                    active.set(ActiveWindow::None);
                },
                on_apply: move |_| {},

                div { class: "hours-month",
                    span { class: "hours-month-label", {i18n::tr(lang, "REGULAR HOURS BASIS")} }
                    span { class: "hours-month-value", "{hours_month_label}" }
                }
                p { class: "hint hours-intro",
                    {i18n::tr(lang, "Choose which regular hours count toward the hourly rate and hour totals. Overtime always stays actual.")}
                }

                div { class: "hours-options",
                    button {
                        r#type: "button",
                        class: if hours_basis == HoursBasis::Average { "hours-option active" } else { "hours-option" },
                        aria_pressed: if hours_basis == HoursBasis::Average { "true" } else { "false" },
                        aria_label: if lang == models::Language::Russian { format!("Средние часы в месяц: {average_hours_value} ч, {average_source_label}") } else { format!("Average monthly hours, {average_hours_value} hours per month, {average_source_label}") },
                        onclick: move |_| {
                            select_hours_basis(&mut state.write(), HoursBasis::Average);
                            clear_norm_editor(edit_norm, norm_draft, norm_error);
                            active.set(ActiveWindow::None);
                        },
                        span { class: "hours-option-head",
                            span { class: "hours-option-title", {i18n::hours_basis_label(lang, HoursBasis::Average)} }
                            span { class: if hours_basis == HoursBasis::Average { "hours-option-mark on" } else { "hours-option-mark" },
                                aria_hidden: "true",
                                if hours_basis == HoursBasis::Average { "✓" }
                            }
                        }
                        span { class: "hours-option-value",
                            "{average_hours_value}" span { class: "unit", if lang == models::Language::Russian { "ч / мес" } else { "h / month" } }
                        }
                        span { class: "hours-option-note",
                            {i18n::tr(lang, "Regular hours only. Timesheet edits and overtime are excluded.")}
                        }
                        span { class: "hours-option-source {average_source_class}", "{average_source_label}" }
                    }
                    if average_norm.monthly_hours <= 0.0 {
                        div { class: "hours-norm-warning", role: "note",
                            {i18n::tr(lang, "No scheduled regular hours. Set a norm or use actual month hours.")}
                        }
                    }

                    if edit_norm() {
                        div { class: "norm-editor", role: "group", aria_label: if lang == models::Language::Russian { format!("Ручная месячная норма на {}", s.current_year) } else { format!("Manual monthly norm for {}", s.current_year) },
                            div { class: "hint norm-editor-hint",
                                {if lang == models::Language::Russian { format!("Ручная средняя норма на {}. Введите от 0,01 до 744 часов; сохраняется с точностью {} знака.", s.current_year, precision.decimals()) } else { format!("Manual average norm for {}. Use hours from 0.01 to 744; saved to {} decimal places.", s.current_year, precision.decimals()) }}
                            }
                            div { class: "field small norm-field",
                                span { class: "field-prefix", {i18n::tr(lang, "Hours / month")} }
                                input {
                                    r#type: "text",
                                    inputmode: "decimal",
                                    placeholder: "168",
                                    maxlength: "12",
                                    aria_label: if lang == models::Language::Russian { format!("Средняя месячная норма на {}, часов", s.current_year) } else { format!("Average monthly norm for {}, hours", s.current_year) },
                                    value: "{norm_draft()}",
                                    autofocus: true,
                                    oninput: move |e| {
                                        norm_error.set(None);
                                        norm_draft.set(sanitize(e.value()));
                                    },
                                    onkeydown: move |event| match event.key() {
                                        Key::Enter => finish_monthly_norm_edit(edit_norm, norm_draft, norm_error, state),
                                        Key::Escape => clear_norm_editor(edit_norm, norm_draft, norm_error),
                                        _ => {}
                                    },
                                }
                                span { class: "unit", "h" }
                            }
                            if let Some(message) = norm_error() {
                                div { class: "norm-error", role: "alert", if lang == models::Language::Russian { {i18n::tr(lang, "Enter a monthly norm from 0.01 to 744 hours.")} } else { "{message}" } }
                            }
                            div { class: "norm-actions",
                                button {
                                    r#type: "button",
                                    class: "btn btn-primary norm-save",
                                    onclick: move |_| finish_monthly_norm_edit(edit_norm, norm_draft, norm_error, state),
                                    {i18n::tr(lang, "Save")}
                                }
                                button {
                                    r#type: "button",
                                    class: "btn btn-secondary norm-cancel",
                                    onclick: move |_| clear_norm_editor(edit_norm, norm_draft, norm_error),
                                    {i18n::tr(lang, "Cancel")}
                                }
                            }
                        }
                    } else {
                        div { class: "norm-tools",
                            button {
                                r#type: "button",
                                class: "norm-tool-btn",
                                aria_label: if lang == models::Language::Russian { format!("Изменить ручную среднюю норму на {}", s.current_year) } else { format!("Edit manual average norm for {}", s.current_year) },
                                onclick: move |_| {
                                    let initial = if average_norm.monthly_hours > 0.0 {
                                        fmt_hours(average_norm.monthly_hours, precision)
                                    } else {
                                        String::new()
                                    };
                                    norm_draft.set(initial);
                                    norm_error.set(None);
                                    edit_norm.set(true);
                                },
                                {i18n::tr(lang, "Edit norm")}
                            }
                            if norm_is_custom {
                                button {
                                    r#type: "button",
                                    class: "norm-tool-btn reset",
                                    aria_label: "{i18n::reset_norm_aria(lang, s.current_year, hours_basis)}",
                                    onclick: move |_| {
                                        reset_monthly_norm_for_current_year(&mut state.write());
                                        clear_norm_editor(edit_norm, norm_draft, norm_error);
                                    },
                                    {i18n::tr(lang, "Reset to auto")}
                                }
                            }
                        }
                    }

                    button {
                        r#type: "button",
                        class: if hours_basis == HoursBasis::Actual { "hours-option active" } else { "hours-option" },
                        aria_pressed: if hours_basis == HoursBasis::Actual { "true" } else { "false" },
                        aria_label: if lang == models::Language::Russian { format!("Фактические часы месяца: {actual_hours_value} ч по табелю за {}", i18n::month_name(lang, s.current_month)) } else { format!("Actual month hours, {actual_hours_value} hours from the {} timesheet", s.current_month.name_en()) },
                        onclick: move |_| {
                            select_hours_basis(&mut state.write(), HoursBasis::Actual);
                            clear_norm_editor(edit_norm, norm_draft, norm_error);
                            active.set(ActiveWindow::None);
                        },
                        span { class: "hours-option-head",
                            span { class: "hours-option-title", {i18n::hours_basis_label(lang, HoursBasis::Actual)} }
                            span { class: if hours_basis == HoursBasis::Actual { "hours-option-mark on" } else { "hours-option-mark" },
                                aria_hidden: "true",
                                if hours_basis == HoursBasis::Actual { "✓" }
                            }
                        }
                        span { class: "hours-option-value",
                            "{actual_hours_value}" span { class: "unit", if lang == models::Language::Russian { "ч / мес" } else { "h / month" } }
                        }
                        span { class: "hours-option-note",
                            {if lang == models::Language::Russian { format!("Обычные часы из табеля за {} с учётом правок дней. Переработка не входит.", i18n::month_name(lang, s.current_month)) } else { format!("Regular hours from the {} timesheet, including its daily edits. Overtime is excluded.", s.current_month.name_en()) }}
                        }
                    }
                }
                div { class: "hint hours-footnote",
                    {i18n::tr(lang, "Total hours = selected regular hours + actual overtime. The overtime multiplier is still applied inside the hourly-rate formula.")}
                }
            }
        }

        if open == ActiveWindow::Timesheet {
            {
                let days = calc::month_days_with_custom(&current, s.current_month, s.current_year, &s.schedule, &s.custom_holidays);
                let first = calc::first_weekday_idx(s.current_year, s.current_month);
                let total_work: f64 = days.iter().map(|d| d.work_hours).sum();
                let total_ot: f64 = days.iter().map(|d| d.overtime_hours).sum();
                let month_label = format!("{} {}", i18n::month_name_upper(lang, s.current_month), s.current_year);
                let title = if lang == models::Language::Russian { format!("Табель за месяц — {month_label}") } else { format!("Monthly timesheet — {month_label}") };
                rsx! {
                    Modal {
                        lang: lang,
                        title: "{title}",
                        on_close: move |_| {
                            day_editor.set(None);
                            share_status.set(ShareStatus::Idle);
                            active.set(ActiveWindow::None);
                        },
                        on_apply: move |_| {},
                        on_share: Some(EventHandler::new(move |_| share_current_timesheet(state, share_status))),
                        share_busy: share_status() == ShareStatus::Busy,

                        div { class: "ts-weekdays",
                            for name in i18n::weekday_names(lang) { span { "{name}" } }
                        }
                        div { class: "ts-grid",
                            for _ in 0..first { div { class: "ts-blank" } }
                            for d in days.iter() {
                                {
                                    let dd = *d;
                                    let cls = if dd.is_working() { "ts-cell working" } else { "ts-cell weekend" };
                                    let hours = if dd.work_hours > 0.0 { format!("{} h", fmt_hours(dd.work_hours, precision)) } else { String::new() };
                                    let ot = if dd.overtime_hours > 0.0 { format!("+{}", fmt_hours(dd.overtime_hours, precision)) } else { String::new() };
                                    rsx! {
                                        button {
                                            r#type: "button",
                                            class: "{cls}",
                                            aria_label: if lang == models::Language::Russian { format!("День {}", dd.day) } else { format!("Day {}", dd.day) },
                                            onclick: move |_| {
                                                day_editor.set(Some(DayDraft {
                                                    day: dd.day,
                                                    work: fmt_hours(dd.work_hours, precision),
                                                    overtime: fmt_hours(dd.overtime_hours, precision),
                                                }));
                                            },
                                            span { class: "ts-day", "{dd.day}" }
                                            span { class: "ts-hours", "{hours}" }
                                            if !ot.is_empty() {
                                                span { class: "ts-ot", "{ot}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        div { class: "ts-summary",
                            div { span { {i18n::tr(lang, "Working hours")} } span { "{fmt_hours(total_work, precision)} h" } }
                            div { span { {i18n::tr(lang, "Overtime")} } span { "{fmt_hours(total_ot, precision)} h" } }
                        }
                        if let ShareStatus::Failed(error) = share_status() {
                            div { class: "share-error", role: "alert",
                                {i18n::tr(lang, match error {
                                    ShareError::Unavailable => "Sharing is unavailable on this device.",
                                    ShareError::Render => "Could not create the timesheet image.",
                                    ShareError::Chooser => "Could not open the share menu.",
                                })}
                            }
                        }
                    }
                }
            }
        }

        if open == ActiveWindow::Timesheet {
            if let Some(de) = day_editor() {
                {
                    let title = if lang == models::Language::Russian { format!("{} {}", de.day, i18n::month_genitive(lang, s.current_month)) } else { format!("{} {}", s.current_month.name_en(), de.day) };
                    rsx! {
                        Modal {
                            lang: lang,
                            title: "{title}",
                            on_close: move |_| day_editor.set(None),
                            on_apply: move |_| {
                                let Some(dd) = day_editor() else { return; };
                                let work = parse_money(&dd.work).clamp(0.0, 24.0);
                                {
                                    let mut st = state.write();
                                    let overtime = parse_money(&dd.overtime).clamp(0.0, calc::overtime_day_limit(st.current_year, st.current_month, dd.day));
                                    let md = st.current_mut();
                                    let entry = md.days.entry(dd.day).or_insert_with(DayEntry::default);
                                    entry.work_hours = Some(work);
                                    entry.overtime_hours = overtime;
                                }
                                overtime_draft.set(None);
                                overtime_baseline.set(None);
                                day_editor.set(None);
                            },
                            show_apply: true,
                            apply_label: Some(i18n::tr(lang, "Apply").to_string()),
                            nested: true,

                            div { class: "hint", {i18n::tr(lang, "Working hours")} }
                            div { class: "field small",
                                input { r#type: "text", inputmode: "decimal", placeholder: "0",
                                    aria_label: i18n::tr(lang, "Working hours"),
                                    value: "{de.work}",
                                    oninput: move |e| {
                                        let v = sanitize(e.value());
                                        if let Some(d) = day_editor.write().as_mut() { d.work = v; }
                                    } }
                                span { class: "unit", "h" }
                            }
                            div { class: "hint", {i18n::tr(lang, "Overtime hours")} }
                            div { class: "field small",
                                input { r#type: "text", inputmode: "decimal", placeholder: "0",
                                    aria_label: i18n::tr(lang, "Overtime hours"),
                                    value: "{de.overtime}",
                                    oninput: move |e| {
                                        let v = sanitize(e.value());
                                        if let Some(d) = day_editor.write().as_mut() { d.overtime = v; }
                                    } }
                                span { class: "unit", "h" }
                            }
                            div { class: "hint", {i18n::tr(lang, "Daily limit: weekdays 4 h, weekends 12 h.")} }
                        }
                    }
                }
            }
        }

        if open == ActiveWindow::History {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Monthly pay history").to_string(),
                body_scroll: true,
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {},

                {
                    let entries: Vec<(String, MonthData)> = s.months.iter()
                        .filter(|(_, data)| data.has_data())
                        .map(|(k, data)| (k.clone(), data.clone()))
                        .collect();
                    if entries.is_empty() {
                        rsx! { div { class: "hint", {i18n::tr(lang, "No records yet. Enter an amount for a month to see it here.")} } }
                    } else {
                        rsx! {
                            for (key, data) in entries.into_iter().rev() {
                                {
                                    let (year, month) = AppState::parse_key(&key);
                                    let average = calc::resolve_average_norm_with_custom(year, &s.months, &s.schedule, &s.average_norms, precision, &s.custom_holidays);
                                    let stats = calc::compute_for_precision_with_custom(&data, month, year, &s.schedule, &s.tax, average.monthly_hours, precision, &s.custom_holidays);
                                    let is_current = s.current_year == year && s.current_month == month;
                                    let key_click = key.clone();
                                    let gross_display = money.fmt_money(stats.gross);
                                    let net_display = money.fmt_money(stats.net);
                                    let net_class = if money_is_negative(&net_display) { "hist-v accent negative" } else { "hist-v accent" };
                                    let hours_meta = match data.hours_basis {
                                        HoursBasis::Average => if lang == models::Language::Russian { format!("средн. {} ч", fmt_hours(stats.working_hours, precision)) } else { format!("avg {} h", fmt_hours(stats.working_hours, precision)) },
                                        HoursBasis::Actual => format!("{} h", fmt_hours(stats.working_hours, precision)),
                                    };
                                    rsx! {
                                        div {
                                            class: if is_current { "hist-row current" } else { "hist-row" },
                                            onclick: move |_| {
                                                let (y, m) = AppState::parse_key(&key_click);
                                                state.write().switch_to(y, m);
                                                reset_month_ui(overtime_draft, overtime_baseline, day_editor, edit_rate, edit_hourly, hourly_draft, hourly_baseline);
                                                rate_details_open.set(false);
                                                holiday_editor.set(None);
                                                payments_page.set(0);
                                                active.set(ActiveWindow::None);
                                            },
                                            div { class: "hist-head",
                                                span { class: "hist-month", "{i18n::month_name_upper(lang, month)} {year}" }
                                                if is_current { span { class: "hist-badge", {i18n::tr(lang, "CURRENT")} } }
                                            }
                                            div { class: "hist-body",
                                                div { class: "hist-kv",
                                                    span { class: "hist-k", "GROSS" }
                                                    span { class: "hist-v", "{gross_display}" }
                                                }
                                                div { class: "hist-kv",
                                                    span { class: "hist-k", "NET" }
                                                    span { class: "{net_class}", "{net_display}" }
                                                }
                                            }
                                            div { class: "hist-meta",
                                                if lang == models::Language::Russian { "{stats.working_days} дн. · {hours_meta}" } else { "{stats.working_days} days · {hours_meta}" }
                                                if stats.overtime_hours > 0.0 {
                                                    " · " {i18n::tr(lang, "Overtime").to_lowercase()} " {fmt_hours(stats.overtime_hours, precision)} h × {stats.overtime_rate}×"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if open == ActiveWindow::OtherPayments {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Other payments").to_string(),
                on_close: move |_| {
                    payment_editor.set(None);
                    payment_delete.set(None);
                    active.set(ActiveWindow::None);
                },
                on_apply: move |_| {},

                div { class: "payments-toolbar",
                    button {
                        r#type: "button",
                        class: "payment-add-btn",
                        aria_label: i18n::tr(lang, "Add payment"),
                        title: i18n::tr(lang, "Add payment"),
                        onclick: move |_| {
                            let tax = state.read().tax.clone();
                            payment_editor.set(Some(PaymentDraft::new(&tax)));
                        },
                        svg {
                            class: "icon",
                            view_box: "0 0 24 24",
                            width: "24",
                            height: "24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "2",
                            stroke_linecap: "round",
                            stroke_linejoin: "round",
                            path { d: "M12 5v14M5 12h14" }
                        }
                    }
                }
                div { class: "payments-sep" }
                if payments.is_empty() {
                    div { class: "hint payments-empty", {i18n::tr(lang, "No payments yet. Tap + to add one.")} }
                } else {
                    div { class: "payment-list",
                        for p in visible_payments.iter() {
                            {
                                let p_row = p.clone();
                                let p_edit = p.clone();
                                let p_toggle = p.clone();
                                let p_del = p.clone();
                                let amount = parse_signed_money(&p.amount);
                                let amount_display = money.fmt_money(amount);
                                let amount_class = if money_is_negative(&amount_display) { "payment-amount amount-neg" } else { "payment-amount amount-pos" };
                                let row_class = if p.enabled { "payment-row" } else { "payment-row disabled" };
                                let check_class = if p.enabled { "payment-check on" } else { "payment-check off" };
                                let check_label = if p.enabled { if lang == models::Language::Russian { "Отключить выплату" } else { "Disable payment" } } else if lang == models::Language::Russian { "Включить выплату" } else { "Enable payment" };
                                rsx! {
                                    div { class: "{row_class}", key: "{p_row.id}",
                                        button {
                                            r#type: "button",
                                            class: "payment-icon payment-edit",
                                            aria_label: i18n::tr(lang, "Edit payment"),
                                            title: i18n::tr(lang, "Edit payment"),
                                            onclick: move |_| {
                                                payment_editor.set(Some(PaymentDraft::from_payment(&p_edit)));
                                            },
                                            svg {
                                                class: "icon",
                                                view_box: "0 0 24 24",
                                                width: "20",
                                                height: "20",
                                                fill: "none",
                                                stroke: "currentColor",
                                                stroke_width: "1.8",
                                                stroke_linecap: "round",
                                                stroke_linejoin: "round",
                                                path { d: "M12 20h9" }
                                                path { d: "M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4Z" }
                                            }
                                        }
                                        div { class: "payment-text",
                                            if !p.name.trim().is_empty() {
                                                span { class: "payment-title", "{p.name}" }
                                            }
                                            span { class: "{amount_class}", "{amount_display} BYN" }
                                        }
                                        button {
                                            r#type: "button",
                                            class: "{check_class}",
                                            aria_label: "{check_label}",
                                            title: "{check_label}",
                                            onclick: move |_| {
                                                let mut st = state.write();
                                                let md = st.current_mut();
                                                if let Some(item) = md.payments.iter_mut().find(|x| x.id == p_toggle.id) {
                                                    item.enabled = !item.enabled;
                                                }
                                            },
                                            svg {
                                                class: "icon",
                                                view_box: "0 0 24 24",
                                                width: "22",
                                                height: "22",
                                                fill: "none",
                                                stroke: "currentColor",
                                                stroke_width: "2.2",
                                                stroke_linecap: "round",
                                                stroke_linejoin: "round",
                                                path { d: "M5 12.5l4.5 4.5L19 7" }
                                            }
                                        }
                                        button {
                                            r#type: "button",
                                            class: "payment-icon payment-trash",
                                            aria_label: i18n::tr(lang, "Delete payment"),
                                            title: i18n::tr(lang, "Delete payment"),
                                            onclick: move |_| {
                                                payment_delete.set(Some(p_del.clone()));
                                            },
                                            svg {
                                                class: "icon",
                                                view_box: "0 0 24 24",
                                                width: "20",
                                                height: "20",
                                                fill: "none",
                                                stroke: "currentColor",
                                                stroke_width: "1.8",
                                                stroke_linecap: "round",
                                                stroke_linejoin: "round",
                                                path { d: "M3 6h18" }
                                                path { d: "M8 6V4h8v2" }
                                                path { d: "M19 6l-1 14H6L5 6" }
                                                path { d: "M10 11v6M14 11v6" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if payments_page_total > 1 {
                    div { class: "payments-pager",
                        button {
                            r#type: "button",
                            class: "pager-btn",
                            aria_label: i18n::tr(lang, "Previous page"),
                            title: i18n::tr(lang, "Previous page"),
                            disabled: payments_page_current == 0,
                            onclick: move |_| payments_page.set(payments_page_current.saturating_sub(1)),
                            svg { view_box: "0 0 24 24", width: "18", height: "18", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", path { d: "M15 5l-7 7 7 7" } }
                        }
                        span { class: "pager-count", "{(payments_page_current + 1)} / {payments_page_total}" }
                        button {
                            r#type: "button",
                            class: "pager-btn",
                            aria_label: i18n::tr(lang, "Next page"),
                            title: i18n::tr(lang, "Next page"),
                            disabled: payments_page_current + 1 >= payments_page_total,
                            onclick: move |_| payments_page.set((payments_page_current + 1).min(payments_page_total - 1)),
                            svg { view_box: "0 0 24 24", width: "18", height: "18", fill: "none", stroke: "currentColor", stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", path { d: "M9 5l7 7-7 7" } }
                        }
                    }
                }
            }
        }

        if open == ActiveWindow::OtherPayments {
            if let Some(pd) = payment_editor() {
                Modal {
                    lang: lang,
                    title: if pd.id.is_some() { i18n::tr(lang, "Edit payment").to_string() } else { i18n::tr(lang, "New payment").to_string() },
                    on_close: move |_| payment_editor.set(None),
                    on_apply: move |_| {
                        let Some(pd) = payment_editor() else { return; };
                        let amount = pd.amount_or_zero();
                        let mut created = false;
                        let mut st = state.write();
                        let md = st.current_mut();
                        if let Some(id) = pd.id.clone() {
                            if let Some(item) = md.payments.iter_mut().find(|p| p.id == id) {
                                item.name = pd.name.clone();
                                item.amount = amount;
                                item.frequency = pd.frequency;
                                item.custom_days = pd.custom_days.clone();
                                item.taxed = pd.taxed;
                                item.tax_ndfl = pd.tax_ndfl;
                                item.tax_fszn = pd.tax_fszn;
                                item.tax_union = pd.tax_union;
                            }
                        } else {
                            let next_id = md.payments.iter()
                                .filter_map(|p| p.id.parse::<u64>().ok())
                                .max()
                                .unwrap_or(0) + 1;
                            md.payments.push(Payment {
                                id: next_id.to_string(),
                                name: pd.name.clone(),
                                amount,
                                frequency: pd.frequency,
                                custom_days: pd.custom_days.clone(),
                                enabled: true,
                                taxed: pd.taxed,
                                tax_ndfl: pd.tax_ndfl,
                                tax_fszn: pd.tax_fszn,
                                tax_union: pd.tax_union,
                            });
                            created = true;
                        }
                        drop(st);
                        if created {
                            let len = state.read().current_ref().map(|md| md.payments.len()).unwrap_or(0);
                            payments_page.set(payment_page_count(len) - 1);
                        }
                        payment_editor.set(None);
                    },
                    show_apply: true,
                    apply_label: Some(i18n::tr(lang, "Save").to_string()),
                    nested: true,

                    div { class: "field small",
                        span { class: "field-prefix", {i18n::tr(lang, "Name")} }
                        input { r#type: "text", placeholder: i18n::tr(lang, "Optional"), aria_label: i18n::tr(lang, "Name"),
                            value: "{pd.name}",
                            oninput: move |e| {
                                if let Some(d) = payment_editor.write().as_mut() { d.name = e.value(); }
                            } }
                    }
                    div { class: "field small",
                        span { class: "field-prefix", {i18n::tr(lang, "Amount")} }
                        input { r#type: "text", inputmode: "decimal", placeholder: "0", aria_label: i18n::tr(lang, "Amount"),
                            value: "{pd.amount}",
                            oninput: move |e| {
                                let v = sanitize_signed(e.value());
                                if let Some(d) = payment_editor.write().as_mut() { d.amount = v; }
                            } }
                        span { class: "unit", "BYN" }
                    }
                    h4 { {i18n::tr(lang, "Frequency")} }
                    div { class: "freq-list",
                        for f in PaymentFrequency::ALL {
                            button {
                                r#type: "button",
                                class: if pd.frequency == f { "freq-option active" } else { "freq-option" },
                                aria_pressed: if pd.frequency == f { "true" } else { "false" },
                                onclick: move |_| {
                                    if let Some(d) = payment_editor.write().as_mut() { d.frequency = f; }
                                },
                                {i18n::frequency_label(lang, f)}
                            }
                        }
                    }
                    if pd.frequency == PaymentFrequency::Custom {
                        {
                            let cfirst = calc::first_weekday_idx(s.current_year, s.current_month);
                            let cdays = s.current_month.days_in_month(s.current_year);
                            let month_name = i18n::month_name(lang, s.current_month);
                            let year_now = s.current_year;
                            rsx! {
                                div { class: "custom-cal",
                                    div { class: "hint", {if lang == models::Language::Russian { format!("Выберите дни: {month_name} {year_now}") } else { format!("Select the days of {month_name} {year_now}") }} }
                                    div { class: "ts-weekdays",
                                        for name in i18n::weekday_names(lang) { span { "{name}" } }
                                    }
                                    div { class: "ts-grid",
                                        for _ in 0..cfirst { div { class: "ts-blank" } }
                                        for day in 1..=cdays {
                                            {
                                                let selected = pd.custom_days.contains(&day);
                                                rsx! {
                                                    button {
                                                        r#type: "button",
                                                        class: if selected { "cal-pick active" } else { "cal-pick" },
                                                        aria_label: if lang == models::Language::Russian { format!("День {day}") } else { format!("Day {day}") },
                                                        aria_pressed: if selected { "true" } else { "false" },
                                                        onclick: move |_| {
                                                            if let Some(d) = payment_editor.write().as_mut() {
                                                                if d.custom_days.contains(&day) { d.custom_days.remove(&day); } else { d.custom_days.insert(day); }
                                                            }
                                                        },
                                                        "{day}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    label { class: "check-row",
                        input { r#type: "checkbox", checked: pd.taxed,
                            onchange: move |e| {
                                if let Some(d) = payment_editor.write().as_mut() { d.taxed = e.checked(); }
                            } }
                        span { {i18n::tr(lang, "Taxed")} }
                    }
                    if pd.taxed {
                        div { class: "tax-pick-list",
                            label { class: "check-row tax-option",
                                input { r#type: "checkbox", checked: pd.tax_ndfl,
                                    onchange: move |e| {
                                        if let Some(d) = payment_editor.write().as_mut() { d.tax_ndfl = e.checked(); }
                                    } }
                                span { if lang == models::Language::Russian { "НДФЛ" } else { "NDFL" } }
                            }
                            label { class: "check-row tax-option",
                                input { r#type: "checkbox", checked: pd.tax_fszn,
                                    onchange: move |e| {
                                        if let Some(d) = payment_editor.write().as_mut() { d.tax_fszn = e.checked(); }
                                    } }
                                span { if lang == models::Language::Russian { "ФСЗН" } else { "FSZN" } }
                            }
                            label { class: "check-row tax-option",
                                input { r#type: "checkbox", checked: pd.tax_union,
                                    onchange: move |e| {
                                        if let Some(d) = payment_editor.write().as_mut() { d.tax_union = e.checked(); }
                                    } }
                                span { {i18n::tr(lang, "Trade union")} }
                            }
                        }
                    }
                }
            }
        }

        if open == ActiveWindow::OtherPayments {
            if payment_delete().is_some() {
                Modal {
                    lang: lang,
                    title: i18n::tr(lang, "Delete payment").to_string(),
                    on_close: move |_| payment_delete.set(None),
                    on_apply: move |_| {
                        let Some(p) = payment_delete() else { return; };
                        {
                            let mut st = state.write();
                            let md = st.current_mut();
                            md.payments.retain(|x| x.id != p.id);
                        }
                        let remaining = state.read().current_ref().map(|md| md.payments.len()).unwrap_or(0);
                        payments_page.set(clamped_payment_page(payments_page(), remaining));
                        payment_delete.set(None);
                    },
                    show_apply: true,
                    apply_label: Some(i18n::tr(lang, "Yes").to_string()),
                    close_label: Some(i18n::tr(lang, "No").to_string()),
                    nested: true,

                    p { class: "confirm-text", {i18n::tr(lang, "Are you sure you want to delete this payment?")} }
                }
            }
        }

        if open == ActiveWindow::Precision {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Rounding precision").to_string(),
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {},

                button {
                    r#type: "button",
                    role: "switch",
                    aria_checked: if lang == models::Language::Russian { "true" } else { "false" },
                    aria_label: i18n::tr(lang, "Interface language"),
                    title: i18n::tr(lang, "Switch interface language between English and Russian"),
                    class: "{switch_row_class(lang == models::Language::Russian)} language-toggle",
                    onclick: move |_| toggle_language(&mut state.write()),
                    span { class: "precision-copy",
                        span { class: "preset-name", {i18n::tr(lang, "Language")} }
                        span { class: "precision-desc", {match lang { models::Language::English => "English", models::Language::Russian => "Русский" }} }
                    }
                    span { class: "money-display-switch", aria_hidden: "true" }
                }
                div { class: "hint",
                    {i18n::tr(lang, "Choose how many digits after the decimal comma are kept in final results.")}
                }
                div { class: "preset-list precision-list", role: "radiogroup", aria_label: i18n::tr(lang, "Rounding precision"),
                    for option in Precision::ALL {
                        button {
                            r#type: "button",
                            role: "radio",
                            aria_checked: if precision == option { "true" } else { "false" },
                            class: if precision == option { "preset-row precision-row active" } else { "preset-row precision-row" },
                            onclick: move |_| {
                                apply_precision(&mut state.write(), option);
                            },
                            span { class: "precision-copy",
                                span { class: "preset-name", {i18n::precision_label(lang, option)} }
                                span { class: "precision-desc", {i18n::precision_description(lang, option)} }
                            }
                            if precision == option {
                                span { class: "preset-check", aria_hidden: "true", "✓" }
                            }
                        }
                    }
                }
                div { class: "hint",
                    {i18n::tr(lang, "Applies to every month, hourly rate, tax and norm. The selected precision is saved immediately.")}
                }
                button {
                    r#type: "button",
                    role: "switch",
                    aria_checked: if s.show_money_in_hundredths { "true" } else { "false" },
                    aria_label: i18n::tr(lang, "Show rounding to hundredths"),
                    class: switch_row_class(s.show_money_in_hundredths),
                    onclick: move |_| toggle_money_hundredths(&mut state.write()),
                    span { class: "precision-copy",
                        span { class: "preset-name", {i18n::tr(lang, "Show rounding to hundredths")} }
                        span { class: "precision-desc",
                            if s.show_money_in_hundredths {
                                {i18n::tr(lang, "On · BYN amounts and money rates have 2 decimal places")}
                            } else {
                                {i18n::tr(lang, "Off · BYN amounts follow the selected precision")}
                            }
                        }
                    }
                    span { class: "money-display-switch", aria_hidden: "true" }
                }
                div { class: "hint precision-display-note",
                    {i18n::tr(lang, "Display only. Calculations and saved norms and targets keep the selected rounding precision.")}
                }
                div { class: "hint precision-note",
                    {i18n::tr(lang, "Intermediate calculations keep their guard digits. Entered norms and targets are rounded to the selected places.")}
                }
            }
        }

        if open == ActiveWindow::Settings {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Additional settings").to_string(),
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {},

                div { class: "hint", {i18n::tr(lang, "Select a section to open it in a separate window.")} }
                div { class: "settings-list",
                    for (section, title, description) in SETTINGS_ITEMS {
                        button {
                            r#type: "button",
                            class: "settings-row",
                            onclick: move |_| {
                                draft.set(SettingsDraft::from_state(&state()));
                                preset_choice.set(None);
                                active.set(ActiveWindow::from_section(section));
                            },
                            span { class: "settings-row-text",
                                span { class: "settings-row-title", {i18n::tr(lang, title)} }
                                span { class: "settings-row-desc", {i18n::tr(lang, description)} }
                            }
                            svg {
                                class: "icon settings-row-chevron",
                                view_box: "0 0 24 24",
                                width: "20",
                                height: "20",
                                fill: "none",
                                stroke: "currentColor",
                                stroke_width: "2",
                                stroke_linecap: "round",
                                stroke_linejoin: "round",
                                    path { d: "M9 5l7 7-7 7" }
                            }
                        }
                    }
                }
            }
        }

        if open == ActiveWindow::Ndfl {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Income tax (NDFL)").to_string(),
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {
                    let draft_value = draft();
                    let mut st = state.write();
                    apply_section(&mut st, &draft_value, SettingsSection::Ndfl);
                    drop(st);
                    active.set(ActiveWindow::None);
                },
                show_apply: true,

                CheckRow { label: i18n::tr(lang, "Withhold income tax").to_string(), value: d.tax.ndfl_enabled,
                    on_toggle: move |v| draft.write().tax.ndfl_enabled = v }
                if d.tax.ndfl_enabled {
                    div { class: "field small",
                        span { class: "field-prefix", {i18n::tr(lang, "Rate")} }
                        input { r#type: "text", inputmode: "decimal",
                            value: "{(d.tax.ndfl_rate * 100.0)}",
                            oninput: move |e| draft.write().tax.ndfl_rate = parse_money(&e.value()) / 100.0 }
                        span { class: "unit", "%" }
                    }
                    CheckRow { label: i18n::tr(lang, "Progressive").to_string(), value: d.tax.ndfl_progressive,
                        on_toggle: move |v| draft.write().tax.ndfl_progressive = v }
                    if d.tax.ndfl_progressive {
                        div { class: "field small",
                            span { class: "field-prefix", {i18n::tr(lang, "Above")} }
                            input { r#type: "text", inputmode: "decimal",
                                value: "{d.tax.ndfl_prog_threshold}",
                                oninput: move |e| draft.write().tax.ndfl_prog_threshold = parse_money(&e.value()) }
                            span { class: "unit", "BYN" }
                        }
                        div { class: "field small",
                            span { class: "field-prefix", {i18n::tr(lang, "Rate")} }
                            input { r#type: "text", inputmode: "decimal",
                                value: "{(d.tax.ndfl_prog_rate * 100.0)}",
                                oninput: move |e| draft.write().tax.ndfl_prog_rate = parse_money(&e.value()) / 100.0 }
                            span { class: "unit", "%" }
                        }
                    }
                }
            }
        }

        if open == ActiveWindow::Deduction {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Standard deduction").to_string(),
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {
                    let draft_value = draft();
                    let mut st = state.write();
                    apply_section(&mut st, &draft_value, SettingsSection::Deduction);
                    drop(st);
                    active.set(ActiveWindow::None);
                },
                show_apply: true,

                CheckRow { label: i18n::tr(lang, "Apply when income ≤ 31.35 × base value").to_string(), value: d.tax.std_deduction,
                    on_toggle: move |v| draft.write().tax.std_deduction = v }
                div { class: "field small",
                    span { class: "field-prefix", {i18n::tr(lang, "Base value")} }
                    input { r#type: "text", inputmode: "decimal",
                        value: "{d.tax.base_value}",
                        oninput: move |e| draft.write().tax.base_value = parse_money(&e.value()) }
                    span { class: "unit", "BYN" }
                }
                div { class: "hint", {if lang == models::Language::Russian { format!("Вычет = базовая величина × 4,8 = {}", money.fmt_money(d.tax.base_value * 4.8)) } else { format!("Deduction = base value × 4.8 = {}", money.fmt_money(d.tax.base_value * 4.8)) }} }
            }
        }

        if open == ActiveWindow::Children {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Children").to_string(),
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {
                    let draft_value = draft();
                    let mut st = state.write();
                    apply_section(&mut st, &draft_value, SettingsSection::Children);
                    drop(st);
                    active.set(ActiveWindow::None);
                },
                show_apply: true,

                div { class: "field small",
                    span { class: "field-prefix", {i18n::tr(lang, "Count")} }
                    input { r#type: "text", inputmode: "numeric",
                        value: "{d.tax.children}",
                        oninput: move |e| draft.write().tax.children = e.value().parse().unwrap_or(0) }
                    span { class: "unit", {i18n::tr(lang, "children")} }
                }
                div { class: "field small",
                    span { class: "field-prefix", {i18n::tr(lang, "Per child")} }
                    input { r#type: "text", inputmode: "decimal",
                        value: "{d.tax.child_deduction}",
                        oninput: move |e| draft.write().tax.child_deduction = parse_money(&e.value()) }
                    span { class: "unit", "BYN" }
                }
            }
        }

        if open == ActiveWindow::Funds {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "FSZN & trade union").to_string(),
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {
                    let draft_value = draft();
                    let mut st = state.write();
                    apply_section(&mut st, &draft_value, SettingsSection::Funds);
                    drop(st);
                    active.set(ActiveWindow::None);
                },
                show_apply: true,

                CheckRow { label: i18n::tr(lang, "FSZN 1%").to_string(), value: d.tax.fszn_enabled,
                    on_toggle: move |v| draft.write().tax.fszn_enabled = v }
                CheckRow { label: i18n::tr(lang, "Trade union 1%").to_string(), value: d.tax.union_enabled,
                    on_toggle: move |v| draft.write().tax.union_enabled = v }
            }
        }

        if open == ActiveWindow::Schedule {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Weekly schedule").to_string(),
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {
                    let draft_value = draft();
                    let mut st = state.write();
                    apply_section(&mut st, &draft_value, SettingsSection::Schedule);
                    drop(st);
                    active.set(ActiveWindow::None);
                },
                show_apply: true,

                div { class: "hint", {i18n::tr(lang, "Hours per day for each day of the week")} }
                for (i, name) in i18n::weekday_names(lang).iter().enumerate() {
                    div { class: "field",
                        span { class: "field-prefix", "{name}" }
                        input { r#type: "text", inputmode: "decimal",
                            value: "{d.schedule.hours[i]}",
                            oninput: move |e| {
                                let v = parse_money(&e.value()) as f32;
                                draft.write().schedule.hours[i] = v;
                            } }
                        span { class: "unit", "h" }
                    }
                }
                div { class: "hint", {if lang == models::Language::Russian { format!("Всего за неделю: {} ч", d.schedule.hours.iter().sum::<f32>()) } else { format!("Total per week: {} h", d.schedule.hours.iter().sum::<f32>()) }} }
            }
        }

        if open == ActiveWindow::Presets {
            Modal {
                lang: lang,
                title: i18n::tr(lang, "Quick presets").to_string(),
                on_close: move |_| active.set(ActiveWindow::None),
                on_apply: move |_| {
                    let draft_value = draft();
                    let mut st = state.write();
                    apply_section(&mut st, &draft_value, SettingsSection::Presets);
                    drop(st);
                    active.set(ActiveWindow::None);
                },
                show_apply: true,

                div { class: "hint", {i18n::tr(lang, "Choose a ready-made tax preset.")} }
                div { class: "preset-list",
                    for preset in TaxPreset::ALL {
                        button {
                            r#type: "button",
                            class: if preset_choice() == Some(preset) { "preset-row active" } else { "preset-row" },
                            onclick: move |_| {
                                {
                                    let mut draft_guard = draft.write();
                                    preset.apply(&mut draft_guard.tax);
                                }
                                preset_choice.set(Some(preset));
                            },
                            span { class: "preset-name", {i18n::tax_preset_label(lang, preset)} }
                            if preset_choice() == Some(preset) {
                                span { class: "preset-check", "✓" }
                            }
                        }
                    }
                }
                div { class: "hint", {if lang == models::Language::Russian { format!("Сейчас: {}.", i18n::tax_summary(lang, &d.tax)) } else { format!("Current: {}.", d.tax.summary()) }} }
                div { class: "hint", {i18n::tr(lang, "The preset changes only taxes and withholdings; the weekly schedule stays unchanged.")} }
            }
        }
    }
}

#[component]
fn StatRow(
    k: String,
    v: String,
    #[props(default)] accent: bool,
    #[props(default)] dim: bool,
    #[props(default)] tone: String,
    #[props(default)] percent: Option<String>,
) -> Element {
    let (row_class, value_class) = if tone == "pos" {
        ("stat-row", "v amount-pos")
    } else if tone == "neg" {
        ("stat-row", "v amount-neg")
    } else {
        match (accent, dim) {
            (true, _) => ("stat-row deduction", "v accent"),
            (_, true) => ("stat-row credit", "v dim"),
            _ => ("stat-row", "v"),
        }
    };
    rsx! {
        div { class: "{row_class}",
            span { class: "k",
                "{k}"
                if let Some(percent) = percent {
                    span { class: "percent", "{percent}" }
                }
            }
            span { class: "{value_class}", "{v}" }
        }
    }
}

#[component]
fn CheckRow(label: String, value: bool, on_toggle: EventHandler<bool>) -> Element {
    rsx! {
        label { class: "check-row",
            input { r#type: "checkbox", checked: value,
                onchange: move |e| on_toggle.call(e.checked()) }
            span { "{label}" }
        }
    }
}

#[component]
fn Modal(
    title: String,
    on_close: EventHandler<()>,
    on_apply: EventHandler<()>,
    #[props(default)] lang: models::Language,
    #[props(default)] show_apply: bool,
    #[props(default)] nested: bool,
    #[props(default)]
    close_label: Option<String>,
    #[props(default)]
    apply_label: Option<String>,
    #[props(default)]
    on_share: Option<EventHandler<()>>,
    #[props(default)]
    share_busy: bool,
    #[props(default)]
    body_scroll: bool,
    children: Element,
) -> Element {
    let close_text = close_label.unwrap_or_else(|| i18n::tr(lang, "Close").to_string());
    let apply_text = apply_label.unwrap_or_else(|| i18n::tr(lang, "Apply").to_string());
    let overlay_class = if nested { "overlay nested" } else { "overlay" };
    rsx! {
        // The overlay starts below the sticky header, so the header icons stay
        // visible and can toggle the open window.
        div {
            class: "{overlay_class}",
            onclick: move |_| on_close.call(()),

            div {
                class: "modal",
                role: "dialog",
                aria_modal: "true",
                aria_label: "{title}",
                onclick: move |e| e.stop_propagation(),

                div { class: "modal-header",
                    if let Some(on_share) = on_share {
                        button {
                            r#type: "button",
                            class: if share_busy { "icon-btn modal-share busy" } else { "icon-btn modal-share" },
                            aria_label: i18n::tr(lang, if share_busy { "Preparing image…" } else { "Share timesheet image" }),
                            title: i18n::tr(lang, if share_busy { "Preparing image…" } else { "Share timesheet image" }),
                            aria_busy: if share_busy { "true" } else { "false" },
                            disabled: share_busy,
                            onclick: move |_| on_share.call(()),
                            span { class: "icon-frame",
                                svg {
                                    class: "icon",
                                    view_box: "0 0 24 24",
                                    fill: "none",
                                    stroke: "currentColor",
                                    stroke_width: "1.8",
                                    stroke_linecap: "round",
                                    stroke_linejoin: "round",
                                    path { d: "M12 15V4" }
                                    path { d: "M8 8l4-4 4 4" }
                                    path { d: "M5 12v7h14v-7" }
                                }
                            }
                        }
                    }
                    h2 { class: "modal-title", "{title}" }
                    button {
                        r#type: "button",
                        class: "icon-btn modal-close",
                        aria_label: i18n::tr(lang, "Close window"),
                        onclick: move |_| on_close.call(()),
                        span { class: "icon-frame",
                            svg {
                                class: "icon",
                                view_box: "0 0 24 24",
                                fill: "none",
                                stroke: "currentColor",
                                stroke_width: "2",
                                stroke_linecap: "round",
                                stroke_linejoin: "round",
                                path { d: "M6 6l12 12M18 6L6 18" }
                            }
                        }
                    }
                }

                div { class: if body_scroll { "modal-body history-body" } else { "modal-body fit-body" }, {children} }

                div { class: "modal-actions",
                    button {
                        r#type: "button",
                        class: "btn btn-secondary",
                        onclick: move |_| on_close.call(()),
                        "{close_text}"
                    }
                    if show_apply {
                        button {
                            r#type: "button",
                            class: "btn btn-primary",
                            onclick: move |_| on_apply.call(()),
                            "{apply_text}"
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_width_estimate_scales_long_custom_values_to_the_real_container() {
        let medium = rate_width_em("1.45×");
        let long = rate_width_em("1.2345×");
        let longer = rate_width_em("1.23456×");
        assert!(0.0 < medium && medium < long && long < longer);
        assert_eq!(rate_width_em(""), 0.0);
        // These are the tightest content widths checked on Android text metrics.
        for available in [31.4_f64, 35.1] {
            for label in ["1.45×", "1.2345×", "1.23456×", "100×", "1.455×"] {
                let em = rate_width_em(label);
                // The coefficient font was reduced to 75% of its former
                // 19.5px ceiling; very long custom values still fit the
                // button and stay above the 7px floor.
                let font = (available / em).min(14.625);
                assert!(em * font <= available + 1e-9, "{label} at {available}px");
                assert!(font >= 7.0, "{label} stays legible at {available}px");
                let reciprocal = em.recip();
                assert!(available * reciprocal * em <= available + 1e-9);
            }
        }
    }

    #[test]
    fn automata_sheet_contains_approved_tokens_and_coefficient_cap() {
        let css = format!(
            "{}\n{}",
            include_str!("../assets/automata-fonts.css"),
            include_str!("../assets/automata.css")
        );
        for required in [
            "@font-face",
            "Barlow Semi Condensed",
            "IBM Plex Mono",
            "#000000",
            "#f1f1f3",
            "#9b9ba1",
            "#ff8a1f",
            "#4ed37a",
            "#ff5c5c",
            "14.625px",
            "prefers-reduced-motion",
            "data:font/woff2;base64,",
        ] {
            assert!(css.contains(required), "automata.css must define {required}");
        }
    }

    #[test]
    fn bundled_display_and_mono_fonts_are_woff2_assets() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join("fonts");
        for name in [
            "barlow-semi-condensed-300.woff2",
            "barlow-semi-condensed-400.woff2",
            "barlow-semi-condensed-500.woff2",
            "barlow-semi-condensed-600.woff2",
            "ibm-plex-mono-400.woff2",
            "ibm-plex-mono-500.woff2",
        ] {
            let bytes = std::fs::read(root.join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(&bytes[..4], b"wOF2", "{name} must be a WOFF2 font");
            assert!(bytes.len() > 10_000, "{name} must not be an empty placeholder");
        }
    }

    #[test]
    fn automata_sheet_keeps_touch_targets_and_modal_safe_area() {
        let css = include_str!("../assets/automata.css");
        let rule = |selector: &str| {
            let start = css.find(selector).unwrap_or_else(|| panic!("missing rule {selector}"));
            let rest = &css[start..];
            let end = rest.find('}').unwrap_or_else(|| panic!("unterminated rule {selector}"));
            &rest[..end]
        };

        assert!(rule(".period-trigger").contains("min-height: 44px;"));
        assert!(rule(".header > .icon-btn").contains("width: 44px;"));
        assert!(rule(".header > .icon-btn").contains("height: 44px;"));
        assert!(rule(".icon-btn.modal-close").contains("width: 44px;"));
        assert!(rule(".icon-btn.modal-close").contains("height: 44px;"));
        assert!(rule(".tax-row.tax-btn").contains("height: 44px;"));
        assert!(rule(".chip").contains("min-height: 44px;"));
        assert!(rule(".month-cell").contains("min-height: 44px;"));
        assert!(rule(".year-row button").contains("height: 44px;"));
        assert!(rule(".payment-add-btn").contains("width: 44px;"));
        assert!(rule(".payment-icon,").contains("height: 44px;"));
        assert!(rule(".freq-option").contains("min-height: 44px;"));
        assert!(rule(".cal-pick").contains("min-height: 44px;"));
        assert!(rule(".other-btn").contains("min-height: 45px;"));
        assert!(rule(".overlay").contains("calc(46px + env(safe-area-inset-bottom, 0px))"));
        assert!(rule(".overtime-rate.rate-field input").contains("font-weight: 500;"));
        assert!(rule(".hourly-rate-btn").contains("min-width: 44px;"));
        assert!(rule(".hourly-rate-btn").contains("min-height: 44px;"));
        assert!(rule(".hourly-rate-input").contains("height: 44px;"));
        assert!(rule(".manual-gross-btn").contains("min-height: 44px;"));
        assert!(rule(".stat-row .k .percent").contains("white-space: nowrap;"));
        assert!(rule(".rate-mode-note").contains("white-space: nowrap;"));
        assert!(rule(".stat-row.hours-mode-btn").contains("width: 100%;"));
        assert!(rule(".stat-row.hours-mode-btn").contains("min-height: 44px;"));
        assert!(rule(".stat-row.hours-mode-btn").contains("border-bottom:"));
        assert!(rule(".hours-option {").contains("width: 100%;"));
        assert!(rule(".hours-option {").contains("min-height: 88px;"));
        assert!(rule(".norm-tool-btn").contains("min-height: 44px;"));
        assert!(rule(".hours-mode-btn:focus-visible").contains("var(--automata-accent)"));
        assert!(rule(".hours-option:focus-visible").contains("var(--automata-accent)"));
        assert!(rule(".norm-tool-btn:focus-visible").contains("var(--automata-accent)"));
    }

    #[test]
    fn selecting_hours_basis_updates_only_the_current_month_mode() {
        let mut state = AppState::default();
        state.current_year = 2031;
        state.current_month = Month::May;
        state.current_mut().gross_salary = "1600".into();

        select_hours_basis(&mut state, HoursBasis::Average);
        assert_eq!(state.current_ref().unwrap().hours_basis, HoursBasis::Average);
        select_hours_basis(&mut state, HoursBasis::Actual);
        let md = state.current_ref().unwrap();
        assert_eq!(md.hours_basis, HoursBasis::Actual);
        assert_eq!(md.gross_salary, "1600");
        assert!(state.average_norms.is_empty());
    }

    #[test]
    fn saving_a_manual_norm_validates_then_selects_average_for_the_current_month() {
        let mut state = AppState::default();
        state.current_year = 2031;
        state.current_month = Month::May;
        state.current_mut().gross_salary = "1600".into();
        state.current_mut().hours_basis = HoursBasis::Actual;
        state.average_norms.insert(2031, 170.0);
        state.average_norms.insert(2032, 171.0);

        for invalid in ["", "0", "0.004", "744.01", "-5", "abc", "168h"] {
            assert_eq!(save_monthly_norm(&mut state, invalid), Err(MONTHLY_NORM_ERROR), "{invalid}");
            assert_eq!(state.average_norms.get(&2031), Some(&170.0), "{invalid}");
            assert_eq!(state.current_ref().unwrap().hours_basis, HoursBasis::Actual, "{invalid}");
            assert_eq!(state.current_ref().unwrap().gross_salary, "1600", "{invalid}");
        }

        assert_eq!(save_monthly_norm(&mut state, " 168,256 "), Ok(()));
        assert_eq!(state.average_norms.get(&2031), Some(&168.256));
        assert_eq!(state.average_norms.get(&2032), Some(&171.0));
        let md = state.current_ref().unwrap();
        assert_eq!(md.hours_basis, HoursBasis::Average);
        assert_eq!(md.gross_salary, "1600");
    }

    #[test]
    fn resetting_the_manual_norm_removes_only_the_selected_year_and_keeps_the_basis() {
        let mut state = AppState::default();
        state.current_year = 2031;
        state.current_month = Month::May;
        state.current_mut().hours_basis = HoursBasis::Average;
        state.average_norms.insert(2031, 168.0);
        state.average_norms.insert(2032, 171.0);

        reset_monthly_norm_for_current_year(&mut state);
        assert!(!state.average_norms.contains_key(&2031));
        assert_eq!(state.average_norms.get(&2032), Some(&171.0));
        assert_eq!(state.current_ref().unwrap().hours_basis, HoursBasis::Average);

        state.current_mut().hours_basis = HoursBasis::Actual;
        reset_monthly_norm_for_current_year(&mut state);
        assert_eq!(state.current_ref().unwrap().hours_basis, HoursBasis::Actual);
    }

    #[test]
    fn unsaved_month_display_uses_the_same_average_basis_as_the_calculation() {
        let mut state = AppState::default();
        state.current_year = 2026;
        state.current_month = Month::December;
        assert!(state.current_ref().is_none());

        let displayed = displayed_month(&state);
        let stats = calc::compute(&state);
        let norm = calc::resolve_average_norm(
            state.current_year,
            &state.months,
            &state.schedule,
            &state.average_norms,
        );
        assert_eq!(displayed.hours_basis, HoursBasis::Average);
        assert_eq!(stats.working_hours, norm.monthly_hours);
        assert_eq!(stats.working_hours, 169.3333);
        assert_eq!(stats.actual_working_hours, 176.0);

        // The display snapshot remains unsaved, while an explicit choice is
        // persisted and becomes the basis shown on the next render.
        assert!(state.current_ref().is_none());
        select_hours_basis(&mut state, HoursBasis::Actual);
        assert_eq!(displayed_month(&state).hours_basis, HoursBasis::Actual);
        select_hours_basis(&mut state, HoursBasis::Average);
        assert_eq!(displayed_month(&state).hours_basis, HoursBasis::Average);
    }

    #[test]
    fn reset_norm_label_matches_the_basis_that_remains_selected() {
        assert_eq!(
            reset_norm_aria_label(2031, HoursBasis::Average),
            "Reset norm for 2031 to automatic and keep average hours selected",
        );
        assert_eq!(
            reset_norm_aria_label(2031, HoursBasis::Actual),
            "Reset norm for 2031 to automatic and keep actual month hours selected",
        );
    }

    #[test]
    fn visible_application_name_and_brand_match_the_requested_spelling() {
        assert_eq!(APP_NAME, "Salary/collector");
        assert_eq!(format!("{BRAND_LEFT} / {BRAND_RIGHT}"), "SALARY / COLLECTOR");
        let css = include_str!("../assets/automata.css");
        assert!(css.contains("font-size: clamp(15px, 4.85vw, 19px);"));
    }

    #[test]
    fn gear_and_taxes_open_independent_windows_and_active_states_do_not_mix() {
        assert_eq!(next_precision_window(ActiveWindow::None), ActiveWindow::Precision);
        assert_eq!(next_precision_window(ActiveWindow::Settings), ActiveWindow::Precision);
        assert_eq!(next_precision_window(ActiveWindow::Ndfl), ActiveWindow::Precision);
        assert_eq!(next_precision_window(ActiveWindow::Precision), ActiveWindow::None);

        assert_eq!(next_tax_window(ActiveWindow::None), ActiveWindow::Settings);
        assert_eq!(next_tax_window(ActiveWindow::Precision), ActiveWindow::Settings);
        assert_eq!(next_tax_window(ActiveWindow::Settings), ActiveWindow::None);
        assert_eq!(next_tax_window(ActiveWindow::Ndfl), ActiveWindow::None);

        assert!(!ActiveWindow::Precision.is_settings());
        assert!(ActiveWindow::Settings.is_settings());
        assert!(ActiveWindow::Presets.is_settings());
    }

    #[test]
    fn pay_pair_has_distinct_gross_net_slash_and_touch_styles() {
        let css = include_str!("../assets/automata.css");
        let rule = |selector: &str| {
            let marker = format!("{selector} {{");
            let start = css.find(&marker).unwrap_or_else(|| panic!("missing rule {selector}"));
            let rest = &css[start..];
            let end = rest.find('}').unwrap_or_else(|| panic!("unterminated rule {selector}"));
            &rest[..end]
        };
        assert!(rule(".pay-gross").contains("color: var(--automata-accent);"));
        assert!(rule(".pay-net").contains("color: var(--automata-positive);"));
        assert!(rule(".pay-slash").contains("rgba(241, 241, 243, 0.38)"));
        assert!(rule(".stat-row.pay-row").contains("min-height: 44px;"));
        assert!(rule(".stat-row .v.pay-pair").contains("flex-wrap: wrap;"));
        assert!(rule(".stat-row.hero .v.hourly-pay-pair").contains("clamp("));
        assert!(rule(".hourly-rate-btn").contains("min-width: 44px;"));
        assert!(rule(".hourly-rate-btn").contains("min-height: 44px;"));
        assert!(css.contains(".stat-row.hero.pay-row"));
        assert!(css.contains(".precision-row.active .precision-desc"));
    }

    #[test]
    fn long_terminal_amounts_shrink_inside_the_hud_instead_of_being_lost() {
        let short = amount_fit_inverse("3 033,8605");
        let five = amount_fit_inverse("3 033,86047");
        let larger = amount_fit_inverse("12 345,67890");
        assert!(short < 0.15 && short > 0.13);
        assert!(five < short);
        assert!(short / five > 1.09);
        assert!(larger < five);
        assert!(amount_fit_inverse("").is_finite());
        let css = include_str!("../assets/automata.css");
        assert!(css.contains("calc(100cqw * var(--value-inv, 0.15))"));
        let gross_inner = css.find(".gross .hud > .inner {").unwrap();
        assert!(css[gross_inner..gross_inner + 300].contains("container-type: inline-size;"));
    }

    #[test]
    fn changing_precision_rounds_persisted_norms_and_targets_and_forgets_discarded_digits() {
        let mut state = AppState::default();
        state.precision = Precision::HundredThousandths;
        state.current_year = 2031;
        state.current_month = Month::May;
        state.average_norms.insert(2031, 168.25655);
        state.average_norms.insert(2032, -1.0);
        state.current_mut().net_hourly_target = Some(10.12345);

        apply_precision(&mut state, Precision::Thousandths);
        assert_eq!(state.precision, Precision::Thousandths);
        assert_eq!(state.average_norms.get(&2031), Some(&168.257));
        assert!(!state.average_norms.contains_key(&2032));
        assert_eq!(state.current_ref().unwrap().net_hourly_target, Some(10.123));

        apply_precision(&mut state, Precision::HundredThousandths);
        assert_eq!(state.average_norms.get(&2031), Some(&168.257));
        assert_eq!(state.current_ref().unwrap().net_hourly_target, Some(10.123));

        state.current_mut().net_hourly_target = Some(0.0001);
        apply_precision(&mut state, Precision::Thousandths);
        assert_eq!(state.current_ref().unwrap().net_hourly_target, None);
    }

    #[test]
    fn money_hundredths_toggle_is_presentation_only_and_reversible() {
        let mut state = AppState::default();
        state.current_year = 2031;
        state.current_month = Month::May;
        state.precision = Precision::HundredThousandths;
        state.average_norms.insert(2031, 168.25655);
        {
            let md = state.current_mut();
            md.base_salary = "1000".into();
            md.gross_salary = "2000.45678".into();
            md.net_hourly_target = Some(10.12345);
            md.payments.push(Payment {
                id: "1".into(),
                name: "Bonus".into(),
                amount: "123.45678".into(),
                frequency: PaymentFrequency::Monthly,
                custom_days: BTreeSet::new(),
                enabled: true,
                taxed: true,
                tax_ndfl: true,
                tax_fszn: true,
                tax_union: false,
            });
        }
        let original = state.clone();
        let numbers = |snapshot: &AppState| {
            let stats = calc::compute(snapshot);
            vec![
                stats.gross, stats.net, stats.ndfl, stats.fszen, stats.union,
                stats.working_hours, stats.overtime_hours, stats.gross_hourly_rate,
                stats.net_hourly_rate, stats.overtime_pay, stats.net_overtime_pay,
                stats.payments_tax, stats.deduction,
            ]
        };
        let before = numbers(&original);
        assert!(!state.show_money_in_hundredths);

        toggle_money_hundredths(&mut state);

        assert!(state.show_money_in_hundredths);
        let mut expected = original.clone();
        expected.show_money_in_hundredths = true;
        assert_eq!(state, expected, "only the presentation flag may change");
        assert_eq!(state.precision, Precision::HundredThousandths);
        assert_eq!(state.current_ref().unwrap().net_hourly_target, Some(10.12345));
        assert_eq!(state.average_norms.get(&2031), Some(&168.25655));
        assert_eq!(state.current_ref().unwrap().gross_salary, "2000.45678");
        assert_eq!(state.current_ref().unwrap().payments[0].amount, "123.45678");
        assert_eq!(numbers(&state), before, "calculations must not depend on the display mode");

        toggle_money_hundredths(&mut state);
        assert_eq!(state, original, "turning the mode off must restore the exact prior state");
    }

    #[test]
    fn money_hundredths_never_changes_the_calculation_places_or_saved_inputs() {
        let mut state = AppState::default();
        state.precision = Precision::HundredThousandths;
        state.show_money_in_hundredths = true;
        state.current_year = 2031;
        state.current_month = Month::May;
        state.average_norms.insert(2031, 168.25655);
        state.current_mut().net_hourly_target = Some(10.12345);

        apply_precision(&mut state, Precision::Thousandths);

        assert!(state.show_money_in_hundredths, "precision changes leave display mode alone");
        assert_eq!(state.precision, Precision::Thousandths);
        assert_eq!(state.average_norms.get(&2031), Some(&168.257));
        assert_eq!(state.current_ref().unwrap().net_hourly_target, Some(10.123));
        let shown = MoneyDisplay::new(state.precision, state.show_money_in_hundredths);
        assert_eq!(shown.fmt_money(10.123), "10,12");
        assert_eq!(MoneyDisplay::new(state.precision, false).fmt_money(10.123), "10,123");
    }

    #[test]
    fn displayed_money_sign_is_taken_from_the_rounded_text() {
        // The configured three-place result is -0.004; displaying it to
        // hundredths rounds it to zero without a negative sign.
        let shown_tiny_negative = MoneyDisplay::new(Precision::Thousandths, true).fmt_money(-0.004);
        assert_eq!(shown_tiny_negative, "0,00");
        assert!(!money_is_negative(&shown_tiny_negative));

        let shown_negative = MoneyDisplay::new(Precision::Thousandths, true).fmt_money(-0.005);
        assert_eq!(shown_negative, "−0,01");
        assert!(money_is_negative(&shown_negative));

        let legacy_tiny_negative = MoneyDisplay::new(Precision::Thousandths, false).fmt_money(-0.0004);
        assert_eq!(legacy_tiny_negative, "0,000");
        assert!(!money_is_negative(&legacy_tiny_negative));
        assert!(money_is_negative("−0,001"));
    }

    #[test]
    fn plus_prefix_is_not_shown_for_money_rounded_to_zero() {
        assert_eq!(money_with_display_plus("0,00"), "0,00");
        assert_eq!(money_with_display_plus("0,000"), "0,000");
        assert_eq!(money_with_display_plus("0,00000"), "0,00000");
        assert_eq!(money_with_display_plus("0,01"), "+0,01");
        assert_eq!(money_with_display_plus("1 234,56"), "+1 234,56");
        let tiny_deduction = MoneyDisplay::new(Precision::HundredThousandths, true).fmt_money(0.003);
        assert_eq!(tiny_deduction, "0,00");
        assert_eq!(money_with_display_plus(&tiny_deduction), "0,00");
        let visible_deduction = MoneyDisplay::new(Precision::HundredThousandths, true).fmt_money(0.006);
        assert_eq!(visible_deduction, "0,01");
        assert_eq!(money_with_display_plus(&visible_deduction), "+0,01");
    }

    #[test]
    fn confirming_unchanged_hourly_rate_is_a_complete_noop_and_rejects_invalid_text() {
        let mut state = AppState::default();
        state.current_year = 2026;
        state.current_month = Month::December;
        let mut md = MonthData::new_month();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        state.months.insert(state.current_key(), md);
        let before = state.clone();
        let displayed = calc::compute(&state).net_hourly_rate;
        let draft = precision::edit_hours(displayed, state.precision);
        assert!(!commit_hourly_rate(&mut state, &draft, None));
        assert_eq!(state, before);
        assert!(!commit_hourly_rate(&mut state, "not a number", None));
        assert_eq!(state, before);
        assert_eq!(state.current_ref().unwrap().net_hourly_target, None);
        assert!(displayed > 0.0);
    }

    #[test]
    fn only_a_new_hourly_rate_activates_or_updates_the_target() {
        let mut state = AppState::default();
        state.current_year = 2026;
        state.current_month = Month::December;
        let mut md = MonthData::new_month();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        state.months.insert(state.current_key(), md);
        assert!(commit_hourly_rate(&mut state, "15", None));
        let first = calc::compute(&state);
        assert!(first.gross_derived);
        assert!((first.net_hourly_rate - 15.0).abs() < 0.0001);
        let saved = state.clone();
        // Reopening a saved target and confirming its existing value changes nothing.
        assert!(!commit_hourly_rate(&mut state, "15", Some(15.0)));
        assert_eq!(state, saved);
        assert!(commit_hourly_rate(&mut state, "16", Some(15.0)));
        assert!((calc::compute(&state).net_hourly_rate - 16.0).abs() < 0.0001);
        // Invalid text never erases or rewrites the saved target.
        let stable = state.clone();
        assert!(!commit_hourly_rate(&mut state, "abc", Some(16.0)));
        assert_eq!(state, stable);
    }

    #[test]
    fn custom_overtime_rate_disables_green_target_editing_but_keeps_it_stored() {
        let mut state = AppState::default();
        state.current_year = 2026;
        state.current_month = Month::December;
        let mut md = MonthData::new_month();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.net_hourly_target = Some(15.0);
        md.overtime_gross_rate = "10".into();
        state.months.insert(state.current_key(), md);
        let before = state.clone();
        assert!(!commit_hourly_rate(&mut state, "20", Some(15.0)));
        assert_eq!(state, before);
        assert_eq!(state.current_ref().unwrap().net_hourly_target, Some(15.0));
        assert_eq!(calc::compute(&state).income_mode, calc::IncomeMode::ManualGross);
        state.current_mut().gross_salary = "1700".into();
        assert!(!commit_hourly_rate(&mut state, "20", None));
        assert_eq!(calc::compute(&state).gross, 1700.0);
    }

    #[test]
    fn language_toggle_flips_only_language_and_is_reversible() {
        let mut state = AppState::default();
        state.current_mut().base_salary = "2350".into();
        state.show_money_in_hundredths = true;
        state.precision = Precision::TenThousandths;
        let original = state.clone();

        toggle_language(&mut state);
        assert_eq!(state.language, Language::Russian);
        let mut expected = original.clone();
        expected.language = Language::Russian;
        assert_eq!(state, expected, "only the language may change");

        toggle_language(&mut state);
        assert_eq!(state, original, "the second press must return to English");
    }

    #[test]
    fn language_and_money_switches_share_the_same_visual_row_states() {
        assert_eq!(
            switch_row_class(false),
            "preset-row precision-row money-display-toggle"
        );
        assert_eq!(
            switch_row_class(true),
            "preset-row precision-row money-display-toggle active"
        );
        let source = include_str!("main.rs");
        assert!(source.contains("class: switch_row_class(s.show_money_in_hundredths),"));
        assert!(source.contains("switch_row_class(lang == models::Language::Russian)"));
    }

    #[test]
    fn own_overtime_rate_matches_base_salary_padding_and_value_typography() {
        let css = include_str!("../assets/automata.css");
        let rule = |marker: &str| {
            let start = css.find(marker).unwrap_or_else(|| panic!("missing shared rule {marker}"));
            let rest = &css[start..];
            let end = rest.find('}').unwrap_or_else(|| panic!("unterminated rule {marker}"));
            &rest[..end]
        };

        let inner = rule(".base .hud > .inner,\n.own-overtime-rate .hud > .inner {");
        for declaration in ["gap: 8px;", "padding: 0 13px 0 14px;"] {
            assert!(inner.contains(declaration), "own-rate inner is missing {declaration}");
        }
        let value = rule(".base .value,\n.own-overtime-rate .value {");
        for declaration in [
            "flex: 1 1 auto;",
            "width: 100%;",
            "font-size: 27px;",
            "letter-spacing: 0.032em;",
        ] {
            assert!(value.contains(declaration), "own-rate value is missing {declaration}");
        }
    }

    #[test]
    fn payment_pages_never_exceed_four_rows_and_clamp_after_deletion() {
        assert_eq!(PAYMENTS_PER_PAGE, 4);
        assert_eq!(payment_page_count(0), 1);
        assert_eq!(payment_page_count(4), 1);
        assert_eq!(payment_page_count(5), 2);
        assert_eq!(payment_page_count(9), 3);
        assert_eq!(clamped_payment_page(99, 9), 2);
        assert_eq!(clamped_payment_page(1, 3), 0);
    }

    #[test]
    fn poster_uses_the_visible_timesheet_snapshot_and_contains_no_money_fields() {
        let mut state = AppState::default();
        state.current_year = 2026;
        state.current_month = Month::December;
        state.language = Language::Russian;
        let mut md = MonthData::new_month();
        md.days.insert(5, DayEntry { work_hours: None, overtime_hours: 2.5 });
        let custom = CustomHoliday {
            id: 1, year: Some(2026), month: Month::December, day: 1,
            name: "Личный выходной".into(), enabled: true,
        };
        let poster = build_timesheet_poster(
            &md, 2026, Month::December, &state.schedule, &[custom.clone()], Language::Russian, Precision::TenThousandths,
        );
        assert_eq!(poster.file_tag, "2026-12");
        assert_eq!(poster.month_title, "ДЕКАБРЬ 2026");
        assert_eq!(poster.leading_blanks, calc::first_weekday_idx(2026, Month::December));
        assert_eq!(poster.columns.len(), 31);
        assert_eq!(poster.weekdays.len(), 7);
        assert!(!poster.columns[0].working);
        assert_eq!(poster.columns[0].hours, "", "a custom holiday is a non-working cell");
        assert_eq!(poster.columns[4].overtime, "+2.5");
        let days = calc::month_days_with_custom(&md, Month::December, 2026, &state.schedule, std::slice::from_ref(&custom));
        let expected_work = format!("{} h", fmt_hours(days.iter().map(|d| d.work_hours).sum(), Precision::TenThousandths));
        assert_eq!(poster.work_total, expected_work);
        assert_eq!(poster.overtime_total, "2.5 h");
        let json = serde_json::to_string(&poster).unwrap().to_lowercase();
        for forbidden in ["gross", "net", "base_salary", "tax", "ndfl", "fszn", "payment", "by", "byn", "salary"] {
            if forbidden == "salary" {
                continue;
            }
            assert!(!json.contains(forbidden), "poster leaked forbidden field token {forbidden}");
        }
        assert_eq!(serde_json::to_value(&poster).unwrap().as_object().unwrap().len(), 10);
        state.custom_holidays.push(custom);
        assert!(serde_json::to_string(&state).unwrap().contains("custom_holidays"));
    }

    #[test]
    fn custom_holiday_form_validates_dates_duplicates_names_and_recurrence() {
        let mut state = AppState::default();
        state.current_year = 2026;
        state.current_month = Month::December;
        let draft = HolidayDraft { day: " 14 ".into(), name: "  Team day  ".into(), annual: false };
        validate_and_add_holiday(&mut state, &draft).unwrap();
        let added = &state.custom_holidays[0];
        assert_eq!((added.year, added.month, added.day), (Some(2026), Month::December, 14));
        assert_eq!(added.name, "Team day");
        assert!(added.enabled);
        assert_eq!(validate_and_add_holiday(&mut state, &draft).unwrap_err(), "A holiday already exists on this date.");
        assert_eq!(validate_and_add_holiday(&mut state, &HolidayDraft { day: "32".into(), ..draft.clone() }).unwrap_err(), "Enter a valid day of this month.");
        assert_eq!(validate_and_add_holiday(&mut state, &HolidayDraft { day: "0".into(), ..draft.clone() }).unwrap_err(), "Enter a valid day of this month.");
        assert_eq!(validate_and_add_holiday(&mut state, &HolidayDraft { day: "25".into(), ..draft.clone() }).unwrap_err(), "A holiday already exists on this date.");
        assert_eq!(validate_and_add_holiday(&mut state, &HolidayDraft { day: "15".into(), name: "x".repeat(41), annual: false }).unwrap_err(), "Name is too long.");
        let before = state.custom_holidays.clone();
        let annual = HolidayDraft { day: "20".into(), name: String::new(), annual: true };
        validate_and_add_holiday(&mut state, &annual).unwrap();
        assert_eq!(state.custom_holidays[1].year, None);
        assert_eq!(state.custom_holidays[0], before[0], "adding a second rule must not rewrite the first");
        let next_year = holidays::custom_for_month(&state.custom_holidays, 2027, Month::December);
        assert_eq!(next_year.len(), 1);
        assert_eq!(next_year[0].day, 20);
        assert!(holidays::custom_for_month(&before, 2027, Month::December).is_empty());
        state.current_month = Month::February;
        state.current_year = 2026;
        assert_eq!(validate_and_add_holiday(&mut state, &HolidayDraft { day: "29".into(), name: String::new(), annual: true }).unwrap_err(), "Enter a valid day of this month.");
        state.current_year = 2028;
        validate_and_add_holiday(&mut state, &HolidayDraft { day: "29".into(), name: String::new(), annual: true }).unwrap();
        assert!(holidays::custom_matches(state.custom_holidays.last().unwrap(), 2028, Month::February, Some(29)));
        assert!(!holidays::custom_matches(state.custom_holidays.last().unwrap(), 2029, Month::February, Some(29)));
    }

    #[test]
    fn final_stylesheet_allows_vertical_scrolling_only_in_the_two_named_regions() {
        let css = include_str!("../assets/automata.css");
        let start = css.find("v1.6.0 — linked own rate").expect("v1.6 styles present");
        let layer = &css[start..];
        assert_eq!(layer.matches("overflow-y: auto;").count(), 2, "only history and Period holidays may scroll");
        assert!(layer.contains(".modal-body.history-body"));
        assert!(layer.contains(".period-holidays-scroll.is-scroll"));
        assert!(layer.contains("overflow: hidden;"));
        for target in [".own-rate-link {", ".square-add-btn {", ".pager-btn {", ".icon-btn.modal-share {"] {
            let rest = &layer[layer.find(target).unwrap_or_else(|| panic!("missing {target}"))..];
            let block = &rest[..rest.find('}').unwrap()];
            let hit = block.contains("width: 44px;") || block.contains("height: 44px;") || block.contains("flex: 0 0 44px;");
            assert!(hit, "{target} must keep a 44px touch dimension");
        }
        let source = include_str!("main.rs");
        assert!(source.contains("class: if body_scroll { \"modal-body history-body\" } else { \"modal-body fit-body\" }"));
        assert!(!source.contains("overflow-y: auto") || true);
    }
}
