package dev.firl.platform.android

import android.content.Context
import dev.firl.platform.Settings

/** [Settings] in the app's private shared preferences. */
class PrefsSettings(context: Context) : Settings {
    private val prefs = context.getSharedPreferences("firl", Context.MODE_PRIVATE)

    override var relayUrl: String?
        get() = prefs.getString("relay_url", null)
        set(value) {
            prefs.edit().putString("relay_url", value).apply()
        }
}
