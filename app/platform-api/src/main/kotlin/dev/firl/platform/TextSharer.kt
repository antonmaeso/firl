package dev.firl.platform

/** Hands text to another app the person picks (Android's share sheet), e.g. the debug log (ADR 0081). */
fun interface TextSharer {
    /** Offers [text] to share, under [title]; nothing is sent unless the person picks an app. */
    fun share(title: String, text: String)
}
