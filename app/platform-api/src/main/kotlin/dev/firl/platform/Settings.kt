package dev.firl.platform

/** Small settings kept on this phone (not secret). */
interface Settings {
    /** The relay the person chose, e.g. `http://192.168.1.50:3340`; null if none. Saved before it returns. */
    var relayUrl: String?

    /**
     * Light, dark, or as the phone is set. Kept across restarts. Compose sees
     * changes: a composable that reads it is drawn again when it changes.
     */
    var appearance: Appearance

    /**
     * The name the owner gave at the welcome; null if none. Kept here, and
     * sent only to the person they meet, at the meeting (ADR 0065).
     */
    var ownName: String?

    /**
     * The owner's photo: a square JPEG of at most 32 KiB ([PhotoPicker]);
     * null if none. Kept here, and sent only to the person they meet, at the
     * meeting (ADR 0065).
     */
    var ownPhoto: ByteArray?
        get() = null
        set(value) = Unit

    /** Was the welcome done or skipped? Then it isn't shown again. */
    var welcomed: Boolean

    /**
     * Dev builds, on a phone with NFC: meet over Bluetooth (the default, ADR 0068 point
     * 12) or NFC, as the person chose on the Meet screen. Kept across
     * restarts; Compose sees changes. Ignored on a phone without NFC and in
     * release builds, which always use Bluetooth (point 13). This default is for fakes; the app's is true.
     */
    var meetByBluetooth: Boolean
        get() = false
        set(value) = Unit
}

/** How the app looks: as the phone is set ([SYSTEM], the default), or always [LIGHT] or [DARK]. */
enum class Appearance {
    SYSTEM,
    LIGHT,
    DARK,
    ;

    /** Should the app be dark, when the phone itself is dark if [systemDark]? */
    fun isDark(systemDark: Boolean): Boolean = when (this) {
        SYSTEM -> systemDark
        LIGHT -> false
        DARK -> true
    }

    companion object {
        /** The appearance saved as [name]; [SYSTEM] when unknown or missing. */
        fun fromName(name: String?): Appearance = entries.find { it.name == name } ?: SYSTEM
    }
}
