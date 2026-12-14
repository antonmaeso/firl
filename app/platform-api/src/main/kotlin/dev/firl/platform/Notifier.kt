package dev.firl.platform

/** Tells the person about messages while they look elsewhere. */
interface Notifier {
    /** Shows a chat's latest message, instead of an earlier one from the same chat. */
    fun show(chatId: String, title: String, text: String)

    /** The chat was opened: its notification goes. */
    fun clear(chatId: String)
}
