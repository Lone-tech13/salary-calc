use crate::models::{AppState, TaxSettings, WorkSchedule};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsSection {
    Ndfl,
    Deduction,
    Children,
    Funds,
    Schedule,
    Presets,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaxPreset {
    Standard,
    NoDeductions,
    NdflOnly,
    NoTaxes,
}

impl TaxPreset {
    pub const ALL: [TaxPreset; 4] = [
        TaxPreset::Standard,
        TaxPreset::NoDeductions,
        TaxPreset::NdflOnly,
        TaxPreset::NoTaxes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TaxPreset::Standard => "Standard",
            TaxPreset::NoDeductions => "No deductions",
            TaxPreset::NdflOnly => "Income tax only",
            TaxPreset::NoTaxes => "No taxes",
        }
    }

    pub fn apply(self, tax: &mut TaxSettings) {
        match self {
            TaxPreset::Standard => {
                tax.ndfl_enabled = true;
                tax.fszn_enabled = true;
                tax.std_deduction = true;
                tax.union_enabled = false;
                tax.ndfl_progressive = false;
            }
            TaxPreset::NoDeductions => {
                tax.ndfl_enabled = true;
                tax.fszn_enabled = true;
                tax.std_deduction = false;
                tax.union_enabled = false;
                tax.ndfl_progressive = false;
            }
            TaxPreset::NdflOnly => {
                tax.ndfl_enabled = true;
                tax.fszn_enabled = false;
                tax.std_deduction = false;
                tax.union_enabled = false;
                tax.ndfl_progressive = false;
            }
            TaxPreset::NoTaxes => {
                tax.ndfl_enabled = false;
                tax.fszn_enabled = false;
                tax.union_enabled = false;
            }
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct SettingsDraft {
    pub tax: TaxSettings,
    pub schedule: WorkSchedule,
}

impl SettingsDraft {
    pub fn from_state(state: &AppState) -> Self {
        Self {
            tax: state.tax.clone(),
            schedule: state.schedule,
        }
    }
}

pub fn apply_section(state: &mut AppState, draft: &SettingsDraft, section: SettingsSection) {
    match section {
        SettingsSection::Ndfl => {
            state.tax.ndfl_enabled = draft.tax.ndfl_enabled;
            state.tax.ndfl_rate = draft.tax.ndfl_rate;
            state.tax.ndfl_progressive = draft.tax.ndfl_progressive;
            state.tax.ndfl_prog_threshold = draft.tax.ndfl_prog_threshold;
            state.tax.ndfl_prog_rate = draft.tax.ndfl_prog_rate;
        }
        SettingsSection::Deduction => {
            state.tax.std_deduction = draft.tax.std_deduction;
            state.tax.base_value = draft.tax.base_value;
        }
        SettingsSection::Children => {
            state.tax.children = draft.tax.children;
            state.tax.child_deduction = draft.tax.child_deduction;
        }
        SettingsSection::Funds => {
            state.tax.fszn_enabled = draft.tax.fszn_enabled;
            state.tax.union_enabled = draft.tax.union_enabled;
        }
        SettingsSection::Schedule => {
            state.schedule = draft.schedule;
        }
        SettingsSection::Presets => {
            state.tax = draft.tax.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppState, WorkSchedule};

    fn baseline() -> AppState {
        AppState::default()
    }

    fn fill_draft(draft: &mut SettingsDraft) {
        draft.tax.ndfl_enabled = false;
        draft.tax.ndfl_rate = 0.21;
        draft.tax.ndfl_progressive = true;
        draft.tax.ndfl_prog_threshold = 1000.0;
        draft.tax.ndfl_prog_rate = 0.27;
        draft.tax.fszn_enabled = false;
        draft.tax.fszn_rate = 0.02;
        draft.tax.union_enabled = true;
        draft.tax.union_rate = 0.03;
        draft.tax.std_deduction = false;
        draft.tax.base_value = 42.0;
        draft.tax.children = 3;
        draft.tax.child_deduction = 75.0;
        draft.schedule = WorkSchedule { hours: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0] };
    }

    #[test]
    fn draft_is_independent_from_committed_state() {
        let state = baseline();
        let original = state.clone();
        let mut draft = SettingsDraft::from_state(&state);

        fill_draft(&mut draft);

        assert_eq!(state, original);
    }

    #[test]
    fn applying_ndfl_only_updates_ndfl_fields() {
        let mut state = baseline();
        let before = state.clone();
        let mut draft = SettingsDraft::from_state(&state);
        fill_draft(&mut draft);

        apply_section(&mut state, &draft, SettingsSection::Ndfl);

        let mut expected = before.tax.clone();
        expected.ndfl_enabled = draft.tax.ndfl_enabled;
        expected.ndfl_rate = draft.tax.ndfl_rate;
        expected.ndfl_progressive = draft.tax.ndfl_progressive;
        expected.ndfl_prog_threshold = draft.tax.ndfl_prog_threshold;
        expected.ndfl_prog_rate = draft.tax.ndfl_prog_rate;
        assert_eq!(state.tax, expected);
        assert_eq!(state.schedule, before.schedule);
    }

    #[test]
    fn applying_deduction_only_updates_deduction_fields() {
        let mut state = baseline();
        let before = state.clone();
        let mut draft = SettingsDraft::from_state(&state);
        fill_draft(&mut draft);

        apply_section(&mut state, &draft, SettingsSection::Deduction);

        let mut expected = before.tax.clone();
        expected.std_deduction = draft.tax.std_deduction;
        expected.base_value = draft.tax.base_value;
        assert_eq!(state.tax, expected);
    }

    #[test]
    fn applying_children_only_updates_children_fields() {
        let mut state = baseline();
        let before = state.clone();
        let mut draft = SettingsDraft::from_state(&state);
        fill_draft(&mut draft);

        apply_section(&mut state, &draft, SettingsSection::Children);

        let mut expected = before.tax.clone();
        expected.children = draft.tax.children;
        expected.child_deduction = draft.tax.child_deduction;
        assert_eq!(state.tax, expected);
    }

    #[test]
    fn applying_funds_only_updates_enabled_flags() {
        let mut state = baseline();
        let before = state.clone();
        let mut draft = SettingsDraft::from_state(&state);
        fill_draft(&mut draft);

        apply_section(&mut state, &draft, SettingsSection::Funds);

        let mut expected = before.tax.clone();
        expected.fszn_enabled = draft.tax.fszn_enabled;
        expected.union_enabled = draft.tax.union_enabled;
        assert_eq!(state.tax, expected);
    }

    #[test]
    fn applying_schedule_only_updates_schedule() {
        let mut state = baseline();
        let before = state.clone();
        let mut draft = SettingsDraft::from_state(&state);
        fill_draft(&mut draft);

        apply_section(&mut state, &draft, SettingsSection::Schedule);

        assert_eq!(state.schedule, draft.schedule);
        assert_eq!(state.tax, before.tax);
    }

    #[test]
    fn applying_presets_window_commits_full_tax_draft_only() {
        let mut state = baseline();
        let before = state.clone();
        let mut draft = SettingsDraft::from_state(&state);
        fill_draft(&mut draft);

        apply_section(&mut state, &draft, SettingsSection::Presets);

        assert_eq!(state.tax, draft.tax);
        assert_eq!(state.schedule, before.schedule);
    }

    #[test]
    fn standard_preset_matches_existing_behavior_inside_the_draft() {
        let state = baseline();
        let mut draft = SettingsDraft::from_state(&state);

        TaxPreset::Standard.apply(&mut draft.tax);

        assert!(draft.tax.ndfl_enabled);
        assert!(draft.tax.fszn_enabled);
        assert!(draft.tax.std_deduction);
        assert!(!draft.tax.union_enabled);
        assert!(!draft.tax.ndfl_progressive);
        assert_eq!(state.tax.ndfl_enabled, true);
    }

    #[test]
    fn no_deductions_preset_matches_existing_behavior_inside_the_draft() {
        let state = baseline();
        let mut draft = SettingsDraft::from_state(&state);

        TaxPreset::NoDeductions.apply(&mut draft.tax);

        assert!(draft.tax.ndfl_enabled);
        assert!(draft.tax.fszn_enabled);
        assert!(!draft.tax.std_deduction);
        assert!(!draft.tax.union_enabled);
        assert!(!draft.tax.ndfl_progressive);
        assert_eq!(state.tax.std_deduction, true);
    }

    #[test]
    fn ndfl_only_preset_matches_existing_behavior_inside_the_draft() {
        let state = baseline();
        let mut draft = SettingsDraft::from_state(&state);

        TaxPreset::NdflOnly.apply(&mut draft.tax);

        assert!(draft.tax.ndfl_enabled);
        assert!(!draft.tax.fszn_enabled);
        assert!(!draft.tax.std_deduction);
        assert!(!draft.tax.union_enabled);
        assert!(!draft.tax.ndfl_progressive);
        assert_eq!(state.tax.fszn_enabled, true);
    }

    #[test]
    fn no_taxes_preset_matches_existing_behavior_inside_the_draft() {
        let state = baseline();
        let mut draft = SettingsDraft::from_state(&state);

        TaxPreset::NoTaxes.apply(&mut draft.tax);

        assert!(!draft.tax.ndfl_enabled);
        assert!(!draft.tax.fszn_enabled);
        assert!(!draft.tax.union_enabled);
        assert_eq!(state.tax.ndfl_enabled, true);
    }

    #[test]
    fn preset_labels_are_in_english() {
        let labels: Vec<&str> = TaxPreset::ALL.iter().map(|preset| preset.label()).collect();
        assert_eq!(
            labels,
            ["Standard", "No deductions", "Income tax only", "No taxes"]
        );
    }
}
