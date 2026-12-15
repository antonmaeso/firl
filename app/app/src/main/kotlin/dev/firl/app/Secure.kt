package dev.firl.app

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.view.WindowManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalContext

/**
 * While on screen: no screenshots or screen recordings of the window, and
 * a blank picture in the recent apps (FLAG_SECURE), for the recovery words.
 * Leaves the flag as it found it, so a window secure all the time stays so.
 */
@Composable
internal fun SecureWindow() {
    val activity = LocalContext.current.activity() ?: return
    DisposableEffect(activity) {
        val window = activity.window
        val flag = WindowManager.LayoutParams.FLAG_SECURE
        val had = window.attributes.flags and flag != 0
        window.addFlags(flag)
        onDispose { if (!had) window.clearFlags(flag) }
    }
}

private tailrec fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}
