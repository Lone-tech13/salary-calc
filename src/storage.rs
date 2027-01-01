use crate::models::AppState;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

#[cfg(target_arch = "wasm32")]
const KEY: &str = "salary_calc_state_v4";

#[cfg(target_arch = "wasm32")]
pub fn load() -> AppState {
    let raw = web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(KEY).ok().flatten());
    match raw {
        Some(json) => parse_and_migrate(
            &json,
            |original| {
                let backup_key = "salary_calc_state_v4_pre_1_5_0_backup";
                web_sys::window()
                    .and_then(|w| w.local_storage().ok().flatten())
                    .map(|s| {
                        s.get_item(backup_key).ok().flatten().is_some()
                            || s.set_item(backup_key, original).is_ok()
                            && s.get_item(backup_key).ok().flatten().as_deref() == Some(original)
                    })
                    .unwrap_or(false)
            },
        ),
        None => AppState::default(),
    }
}
#[cfg(target_arch = "wasm32")]
pub fn save(state: &AppState) {
    if let (Some(win), Ok(json)) = (web_sys::window(), serde_json::to_string(state)) {
        if let Ok(Some(s)) = win.local_storage() {
            let _ = s.set_item(KEY, &json);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn state_path_in(base: &Path) -> PathBuf {
    base.join("salary_calc").join("state.json")
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
fn path() -> Option<PathBuf> {
    let dir = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    Some(state_path_in(&dir))
}

#[cfg(target_os = "android")]
fn android_files_dir() -> Option<PathBuf> {
    use jni::objects::{JObject, JString};
    use std::mem::ManuallyDrop;

    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    // The context is owned by the Android runtime. Do not delete this reference
    // when the wrapper is dropped.
    let context = ManuallyDrop::new(unsafe { JObject::from_raw(ctx.context().cast()) });

    let files_dir = env
        .call_method(&*context, "getFilesDir", "()Ljava/io/File;", &[])
        .ok()?
        .l()
        .ok()?;
    let path_obj = env
        .call_method(&files_dir, "getAbsolutePath", "()Ljava/lang/String;", &[])
        .ok()?
        .l()
        .ok()?;
    let path_string = JString::from(path_obj);
    let path: String = env.get_string(&path_string).ok()?.into();

    let _ = env.delete_local_ref(path_string);
    let _ = env.delete_local_ref(files_dir);

    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

#[cfg(target_os = "android")]
fn path() -> Option<PathBuf> {
    use std::sync::OnceLock;
    static FILES_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILES_DIR
        .get_or_init(android_files_dir)
        .as_ref()
        .map(|dir| state_path_in(dir))
}

#[cfg(not(target_arch = "wasm32"))]
fn load_from(path: &Path) -> AppState {
    let Some(raw) = std::fs::read_to_string(path).ok() else {
        return AppState::default();
    };
    parse_and_migrate(&raw, |original| backup_before_migration(path, original))
}

/// True when migration would reduce at least one persisted overtime value.
fn needs_overtime_backup(state: &AppState) -> bool {
    state.months.iter().any(|(key, md)| {
        let (year, month) = AppState::parse_key(key);
        crate::calc::overtime_needs_clamp(md, month, year)
    })
}

fn parse_and_migrate(raw: &str, write_backup: impl FnOnce(&str) -> bool) -> AppState {
    let Ok(mut state) = serde_json::from_str::<AppState>(raw) else {
        return AppState::default();
    };
    if needs_overtime_backup(&state) && !write_backup(raw) {
        // Never silently replace unbacked-up history. The in-memory calculation
        // still enforces the daily limits defensively; the next load retries.
        return state;
    }
    crate::calc::migrate_state(&mut state);
    state
}

#[cfg(not(target_arch = "wasm32"))]
fn backup_before_migration(path: &Path, original: &str) -> bool {
    use std::io::Write;
    let Some(dir) = path.parent() else { return false; };
    let base = dir.join("state.pre-1.5.0.backup.json");
    for attempt in 0..1000u32 {
        let candidate = if attempt == 0 {
            base.clone()
        } else {
            dir.join(format!("state.pre-1.5.0.{attempt}.backup.json"))
        };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(mut file) => return file.write_all(original.as_bytes()).is_ok(),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if std::fs::read_to_string(&candidate).map(|s| s == original).unwrap_or(false) {
                    return true;
                }
            }
            Err(_) => return false,
        }
    }
    false
}

#[cfg(not(target_arch = "wasm32"))]
fn save_to(path: &Path, state: &AppState) -> std::io::Result<()> {
    let json = serde_json::to_string(state)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, json)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load() -> AppState {
    path().map(|p| load_from(&p)).unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save(state: &AppState) {
    if let Some(path) = path() {
        let _ = save_to(&path, state);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::fs;

    fn test_path(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "salary-calc-storage-{}-{}",
            std::process::id(),
            name
        ));
        let _ = fs::remove_dir_all(&base);
        state_path_in(&base)
    }

    #[test]
    fn file_store_roundtrip_preserves_state() {
        let path = test_path("roundtrip");
        let mut state = AppState::default();
        state.tax.ndfl_rate = 0.15;
        state.schedule.hours[0] = 7.5;
        state.current_year = 2031;
        state.average_norms.insert(2031, 168.25);
        state.precision = crate::models::Precision::HundredThousandths;
        state.show_money_in_hundredths = true;
        state.language = crate::models::Language::Russian;
        let mut md = crate::models::MonthData::new_default();
        md.base_salary = "1200".into();
        md.gross_salary = "1600".into();
        md.net_hourly_target = Some(12.34);
        md.overtime_gross_rate = "10.12345".into();
        md.hours_basis = crate::models::HoursBasis::Average;
        md.days.insert(3, crate::models::DayEntry { work_hours: Some(6.5), overtime_hours: 1.5 });
        md.payments.push(crate::models::Payment {
            id: "1".into(),
            name: "Bonus".into(),
            amount: "150".into(),
            frequency: crate::models::PaymentFrequency::Weekdays,
            custom_days: std::collections::BTreeSet::from([2, 9]),
            enabled: true,
            taxed: true,
            tax_ndfl: true,
            tax_fszn: false,
            tax_union: true,
        });
        state.months.insert("2031-05".into(), md);

        save_to(&path, &state).unwrap();

        assert_eq!(load_from(&path), state);
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn legacy_json_without_new_fields_loads_and_migrates_overtime() {
        let mut state = AppState::default();
        let mut md = crate::models::MonthData::new_default();
        md.base_salary = "880".into();
        md.gross = "1500".into();
        md.overtime_hours = "13".into();
        state.months.insert("2027-01".into(), md);

        // Simulate the old saved format: no `days`, `payments` or manual `gross_salary`.
        // The hourly target did not exist either and must load as `None`.
        let mut value = serde_json::to_value(&state).unwrap();
        let month = value.get_mut("months").and_then(|m| m.as_object_mut())
            .and_then(|m| m.get_mut("2027-01")).and_then(|m| m.as_object_mut())
            .unwrap();
        month.remove("days");
        month.remove("payments");
        month.remove("gross_salary");
        month.remove("net_hourly_target");
        month.remove("hours_basis");
        value.as_object_mut().unwrap().remove("average_norms");
        value.as_object_mut().unwrap().remove("precision");
        value.as_object_mut().unwrap().remove("show_money_in_hundredths");
        let path = test_path("legacy");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, serde_json::to_string(&value).unwrap()).unwrap();

        let loaded = load_from(&path);
        let md = loaded.months.get("2027-01").unwrap();
        assert_eq!(md.base_salary, "880");
        // Legacy manual gross is preserved in data, but no longer used by the calculation.
        assert_eq!(md.gross, "1500");
        assert!(md.gross_salary.is_empty());
        assert_eq!(md.net_hourly_target, None);
        assert_eq!(md.hours_basis, crate::models::HoursBasis::Actual);
        assert!(loaded.average_norms.is_empty());
        assert_eq!(loaded.precision, crate::models::Precision::TenThousandths);
        assert!(!loaded.show_money_in_hundredths);
        assert!(md.overtime_hours.is_empty());
        assert!(md.days.values().all(|d| d.work_hours.is_none()));
        let schedule = loaded.schedule;
        let days = crate::calc::month_days(md, crate::models::Month::January, 2027, &schedule);
        let total: f64 = days.iter().map(|d| d.overtime_hours).sum();
        assert!((total - 13.0).abs() < 0.001);
        let stats = crate::calc::compute_for(md, crate::models::Month::January, 2027, &schedule, &loaded.tax, 0.0);
        assert_eq!(stats.gross, 880.0);
        assert!(stats.net > 0.0);
        assert!(stats.net_hourly_rate > 0.0);
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn loaded_manual_norms_are_normalized_and_invalid_ones_are_ignored() {
        let mut state = AppState::default();
        state.average_norms.insert(2030, -4.0);
        state.average_norms.insert(2031, 168.256);
        state.average_norms.insert(2032, 0.0);
        state.average_norms.insert(2033, 800.0);
        let path = test_path("norms");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, serde_json::to_string(&state).unwrap()).unwrap();

        let loaded = load_from(&path);
        assert_eq!(loaded.average_norms.len(), 1);
        assert_eq!(loaded.average_norms.get(&2031), Some(&168.256));
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn missing_or_corrupt_file_loads_defaults() {
        let path = test_path("corrupt");
        assert_eq!(load_from(&path), AppState::default());

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"not valid json").unwrap();

        assert_eq!(load_from(&path), AppState::default());
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn overtime_migration_writes_exact_untouched_backup_before_clamping() {
        let path = test_path("overtime-backup");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut state = AppState::default();
        let mut md = crate::models::MonthData::new_default();
        md.base_salary = "1000".into();
        md.gross_salary = "1600".into();
        md.days.insert(1, crate::models::DayEntry { work_hours: Some(8.0), overtime_hours: 9.0 });
        state.months.insert("2027-03".into(), md);
        let raw = serde_json::to_string(&state).unwrap();
        fs::write(&path, &raw).unwrap();

        let loaded = load_from(&path);
        let month = loaded.months.get("2027-03").unwrap();
        assert_eq!(month.days[&1].overtime_hours, 4.0);
        assert_eq!(month.days[&1].work_hours, Some(8.0));
        let backup = path.parent().unwrap().join("state.pre-1.5.0.backup.json");
        assert_eq!(fs::read_to_string(&backup).unwrap(), raw);

        // The next load no longer needs migration and must not overwrite the backup.
        fs::write(&path, serde_json::to_string(&loaded).unwrap()).unwrap();
        let again = load_from(&path);
        assert_eq!(again.months["2027-03"].days[&1].overtime_hours, 4.0);
        assert_eq!(fs::read_to_string(&backup).unwrap(), raw);
        let _ = fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn legacy_files_default_to_english_and_unset_overtime_rate() {
        let mut value = serde_json::to_value(AppState::default()).unwrap();
        let map = value.as_object_mut().unwrap();
        map.remove("language");
        let mut month = serde_json::to_value(crate::models::MonthData::new_default()).unwrap();
        month.as_object_mut().unwrap().remove("overtime_gross_rate");
        map.insert("months".into(), serde_json::json!({"2027-01": month}));
        let state = parse_and_migrate(&serde_json::to_string(&value).unwrap(), |_| true);
        assert_eq!(state.language, crate::models::Language::English);
        assert!(state.months["2027-01"].overtime_gross_rate.is_empty());
    }
}
