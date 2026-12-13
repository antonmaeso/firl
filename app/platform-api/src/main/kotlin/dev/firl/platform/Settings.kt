package dev.firl.platform

/** Small settings kept on this phone (not secret). */
interface Settings {
    /** The relay to use, e.g. `http://192.168.1.50:3340`; null until set up. */
    var relayUrl: String?
}
