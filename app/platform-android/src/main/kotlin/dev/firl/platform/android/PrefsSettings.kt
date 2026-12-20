package dev.firl.platform.android

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import dev.firl.platform.Appearance
import dev.firl.platform.Settings
import java.util.Base64

/** [Settings] in the app's private shared preferences. */
class PrefsSettings(context: Context) : Settings {
    private val prefs = context.getSharedPreferences("firl", Context.MODE_PRIVATE)

    override var relayUrl: String?
        get() = prefs.getString("relay_url", null)
        set(value) {
            // At once, not later: the app may restart right after.
            prefs.edit().putString("relay_url", value).commit()
        }

    override var ownName: String?
        get() = prefs.getString("own_name", null)
        set(value) {
            prefs.edit().putString("own_name", value).apply()
        }

    // As Base64: at most 32 KiB, so about 44 KiB of text.
    override var ownPhoto: ByteArray?
        get() = prefs.getString("own_photo", null)?.let { runCatching { Base64.getDecoder().decode(it) }.getOrNull() }
        set(value) {
            prefs.edit().putString("own_photo", value?.let { Base64.getEncoder().encodeToString(it) }).apply()
        }

    override var welcomed: Boolean
        get() = prefs.getBoolean("welcomed", false)
        set(value) {
            // At once: the app may be closed right after the welcome.
            prefs.edit().putBoolean("welcomed", value).commit()
        }

    // Compose state, so the Meet screen changes carrier as soon as the person picks.
    private var bluetooth by mutableStateOf(prefs.getBoolean("meet_by_bluetooth", MEET_BY_BLUETOOTH_FIRST))

    override var meetByBluetooth: Boolean
        get() = bluetooth
        set(value) {
            bluetooth = value
            prefs.edit().putBoolean("meet_by_bluetooth", value).apply()
        }

    // Compose state, so the theme changes as soon as the person picks.
    private var shown by mutableStateOf(Appearance.fromName(prefs.getString("appearance", null)))

    override var appearance: Appearance
        get() = shown
        set(value) {
            shown = value
            prefs.edit().putString("appearance", value.name).apply()
        }
}

/** A phone with NFC too meets over Bluetooth until the person switches to NFC (the user's choice, 2026-12-18, ADR 0068 point 12). */
internal const val MEET_BY_BLUETOOTH_FIRST = true
