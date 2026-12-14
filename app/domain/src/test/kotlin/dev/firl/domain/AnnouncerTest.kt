package dev.firl.domain

import java.lang.reflect.Proxy
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class AnnouncerTest {
    private val me = Person("aa", "me", true)
    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "Bo", false)
    private val events = MutableSharedFlow<Change>()

    private val phone = object : Messenger by nothing() {
        override val changes = events
        override fun chat(chatId: String) = when (chatId) {
            "ana" -> Chat("ana", "Ana", listOf(me, ana), true)
            "pals" -> Chat("pals", "pals", listOf(me, ana, bo), true)
            else -> error("damaged")
        }
    }

    private suspend fun arrives(chat: String, text: String?, from: Person = ana) =
        events.emit(Change.MessageReceived(chat, Message("m", from, 1, text)))

    @Test
    fun messagesAreNewsUnlessTheirChatIsOnTheScreen() = runTest {
        val session = PhoneSession { phone }
        val announcer = Announcer(session)
        val news = mutableListOf<News>()
        backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) { announcer.news.toList(news) }
        session.open(null)

        arrives("ana", "hi")
        arrives("pals", "hello", bo)
        assertEquals(listOf(News("ana", "Ana", "hi"), News("pals", "pals", "Bo: hello")), news)

        news.clear()
        announcer.opened("ana")
        arrives("ana", "seen already")
        arrives("pals", "elsewhere")
        assertEquals(listOf("pals"), news.map { it.chatId })

        // Another chat opened before this one was gone from the screen.
        news.clear()
        announcer.opened("pals")
        announcer.closed("ana")
        arrives("pals", "seen too")
        announcer.closed("pals")
        arrives("pals", "away again")
        assertEquals(listOf("Ana: away again"), news.map { it.text })
    }

    @Test
    fun nothingElseIsNewsAndAProblemEndsNothing() = runTest {
        val session = PhoneSession { phone }
        val news = mutableListOf<News>()
        backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) { Announcer(session).news.toList(news) }
        session.open(null)
        events.emit(Change.ChatChanged("ana"))
        events.emit(Change.MetAgain(ana))
        arrives("ana", null)
        assertEquals(emptyList(), news)
        arrives("damaged", "still told")
        arrives("ana", "and the next")
        assertEquals(listOf("still told", "and the next"), news.map { it.text })
    }
}

private fun nothing(): Messenger = Proxy.newProxyInstance(
    Messenger::class.java.classLoader,
    arrayOf(Messenger::class.java),
) { _, _, _ -> error("not used") } as Messenger
