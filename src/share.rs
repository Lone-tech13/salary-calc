use serde::Serialize;

/// Immutable text model sent to the native PNG renderer. It deliberately has
/// no salary, tax, payment or balance fields: only what the monthly timesheet
/// window itself shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PosterColumn {
    pub day: u8,
    pub working: bool,
    pub hours: String,
    pub overtime: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TimesheetPoster {
    pub file_tag: String,
    pub share_label: String,
    pub month_title: String,
    pub weekdays: Vec<String>,
    pub leading_blanks: usize,
    pub columns: Vec<PosterColumn>,
    pub work_label: String,
    pub work_total: String,
    pub overtime_label: String,
    pub overtime_total: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareError {
    Unavailable,
    Render,
    Chooser,
}

#[cfg(not(target_os = "android"))]
pub fn share_timesheet(_poster: &TimesheetPoster) -> Result<(), ShareError> {
    Err(ShareError::Unavailable)
}

#[cfg(target_os = "android")]
pub fn share_timesheet(poster: &TimesheetPoster) -> Result<(), ShareError> {
    use jni::objects::{JObject, JValue};
    use std::mem::ManuallyDrop;

    let json = serde_json::to_string(poster).map_err(|_| ShareError::Render)?;
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.map_err(|_| ShareError::Unavailable)?;
    let mut env = vm.attach_current_thread().map_err(|_| ShareError::Unavailable)?;
    // The activity belongs to the Android runtime; never delete this reference.
    let activity = ManuallyDrop::new(unsafe { JObject::from_raw(ctx.context().cast()) });
    let payload = env.new_string(json).map_err(|_| ShareError::Render)?;
    let payload = JObject::from(payload);
    let result = env
        .call_method(
            &*activity,
            "shareTimesheetPoster",
            "(Ljava/lang/String;)I",
            &[JValue::Object(&payload)],
        )
        .map_err(|_| ShareError::Render)?;
    let code = result.i().unwrap_or(2);
    match code {
        0 => Ok(()),
        3 => Err(ShareError::Chooser),
        _ => Err(ShareError::Render),
    }
}
