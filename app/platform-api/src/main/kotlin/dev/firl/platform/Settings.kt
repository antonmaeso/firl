package dev.firl.platform

/** Small settings kept on this phone (not secret). */
interface Settings {
    /** The relay the person chose, e.g. `http://192.168.1.50:3340`; null if none. Saved before it returns. */
    var relayUrl: String?
}
