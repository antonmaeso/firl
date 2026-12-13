package dev.firl.platform

/** Where this app may keep its files (private to the app). */
fun interface AppFolder {
    /** An absolute path. */
    fun path(): String
}
