package dev.dioxus.main

import android.os.Process
import androidx.annotation.Keep
import io.github.lonetech13.salarycollector.BuildConfig

typealias BuildConfig = BuildConfig

class MainActivity : WryActivity() {
    /**
     * Called from Rust through JNI after the user taps the share button in the
     * monthly timesheet. Returns 0 when the system chooser was opened, or a
     * non-zero error code which the web view renders inline.
     */
    @Keep
    fun shareTimesheetPoster(payload: String): Int = TimesheetShare.share(this, payload)

    override fun onDestroy() {
        super.onDestroy()
        // tao/wry can only initialize their Android WebView runtime once per
        // process. Finish the process after the activity is really destroyed
        // so the next launch gets a fresh native runtime instead of a blank
        // WebView. Rotation is handled without recreating the activity.
        Process.killProcess(Process.myPid())
    }
}
