package dev.firl.app

import android.app.Activity
import android.app.Application
import android.os.Bundle
import android.view.WindowManager

/**
 * Sets `FLAG_SECURE` on the window of every activity of the app, also those
 * of libraries (the QR scanner's): no screenshots, no screen recording or
 * casting, and a blank preview in Recents (ADR 0070). Compose dialogs and
 * menus inherit it from their activity. Release builds always; dev builds
 * not, as the phone tests read screenshots ([SECURE_SCREENS]).
 */
internal object SecureScreens : Application.ActivityLifecycleCallbacks {
    /** Starts guarding every activity created from now on, if this variant wants it. */
    fun install(app: Application, on: Boolean = SECURE_SCREENS) {
        if (on) app.registerActivityLifecycleCallbacks(this)
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {
        activity.window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
    }

    override fun onActivityStarted(activity: Activity) = Unit

    override fun onActivityResumed(activity: Activity) = Unit

    override fun onActivityPaused(activity: Activity) = Unit

    override fun onActivityStopped(activity: Activity) = Unit

    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit

    override fun onActivityDestroyed(activity: Activity) = Unit
}
