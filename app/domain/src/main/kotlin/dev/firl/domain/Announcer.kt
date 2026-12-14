package dev.firl.domain

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.mapNotNull

/** A message to tell the person about while they look elsewhere. */
data class News(val chatId: String, val title: String, val text: String)

/** Decides which messages are worth a notification: all but those in the chat on the screen. */
class Announcer(private val session: PhoneSession) {
    @Volatile
    private var looking: String? = null

    /** [chatId] came on the screen, with the phone awake. */
    fun opened(chatId: String) {
        looking = chatId
    }

    /** [chatId] left the screen. */
    fun closed(chatId: String) {
        if (looking == chatId) looking = null
    }

    /** Messages from now on, once the phone is open. Collect it off the main thread. */
    @OptIn(ExperimentalCoroutinesApi::class)
    val news: Flow<News> = session.messenger.filterNotNull().flatMapLatest { phone ->
        phone.changes.mapNotNull { change ->
            (change as? Change.MessageReceived)?.takeIf { it.chatId != looking }?.let { about(phone, it) }
        }
    }

    private fun about(phone: Messenger, change: Change.MessageReceived): News? {
        val text = change.message.text ?: return null
        // One chat that can't be read mustn't end the news about the others.
        val chat = runCatching { phone.chat(change.chatId) }.getOrNull()
        val author = change.message.author.name
        return when {
            chat == null || chat.name == author -> News(change.chatId, author, text)
            else -> News(change.chatId, chat.name, "$author: $text")
        }
    }
}
