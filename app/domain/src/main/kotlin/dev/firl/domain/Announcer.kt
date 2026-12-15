package dev.firl.domain

import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.launch

/** A message to tell the person about while they look elsewhere. */
data class News(val chatId: String, val title: String, val text: String) {
    /** 🔒 Leaves out [title] and [text]: names and what people write never go into a log (K60). */
    override fun toString() = "News($chatId)"
}

/** Decides which messages are worth a notification: all but those in the chat on the screen. */
class Announcer(private val session: PhoneSession) {
    private val lock = Any()
    private var looking: String? = null

    /** The latest news of each chat that wasn't told yet. */
    private val waiting = LinkedHashMap<String, News>()

    /**
     * [chatId] came on the screen, with the phone awake. From when this
     * returns nothing is told about it: remove what was told before after.
     */
    fun opened(chatId: String): Unit = synchronized(lock) {
        looking = chatId
        waiting.remove(chatId)
    }

    /** [chatId] left the screen. */
    fun closed(chatId: String): Unit = synchronized(lock) { if (looking == chatId) looking = null }

    /**
     * Tells messages from now on to [show], once the phone is open. After a
     * long absence hundreds arrive at once: each chat's latest is told, at
     * most once a second, as Android drops what comes faster. Never ends.
     */
    @OptIn(ExperimentalCoroutinesApi::class)
    suspend fun tell(show: (News) -> Unit): Unit = coroutineScope {
        val bell = Channel<Unit>(Channel.CONFLATED)
        launch {
            // Only notes it down: whoever is slow here loses events.
            session.messenger.filterNotNull().flatMapLatest { it.changes }
                .filterIsInstance<Change.MessageReceived>().collect { change ->
                    val news = about(change) ?: return@collect
                    synchronized(lock) {
                        if (news.chatId != looking) {
                            waiting.remove(news.chatId)
                            waiting[news.chatId] = news
                        }
                    }
                    bell.trySend(Unit)
                }
        }
        for (ring in bell) {
            // Under the lock, so it can't come after the chat was opened.
            synchronized(lock) {
                waiting.values.forEach(show)
                waiting.clear()
            }
            delay(1.seconds)
        }
    }

    private fun about(change: Change.MessageReceived): News? {
        val text = change.message.text ?: return null
        val author = change.message.author.name
        return when (change.chatName) {
            "", author -> News(change.chatId, author, text)
            else -> News(change.chatId, change.chatName, "$author: $text")
        }
    }
}
