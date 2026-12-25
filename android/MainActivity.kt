package dev.dioxus.main

import android.os.Process
import io.github.lonetech13.salarycollector.BuildConfig

typealias BuildConfig = BuildConfig

class MainActivity : WryActivity() {
    override fun onDestroy() {
        super.onDestroy()
        // tao/wry can only initialize their Android WebView runtime once per
        // process. Finish the process after the activity is really destroyed
        // so the next launch gets a fresh native runtime instead of a blank
        // WebView. Rotation is handled without recreating the activity.
        Process.killProcess(Process.myPid())
    }
}
