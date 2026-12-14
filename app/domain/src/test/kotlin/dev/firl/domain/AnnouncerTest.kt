package dev.firl.domain

import java.lang.reflect.Proxy
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest

@OptIn(ExperimentalCoroutinesApi::class)
class AnnouncerTest {
    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "Bo", false)
    private val events = MutableSharedFlow<Change>()
    private val phone = object : Messenger by nothing() {
        override val changes = events
    }
    private val session = PhoneSession { phone }
    private val announcer = Announcer(session)
    private val told = mutableListOf<News>()

    private suspend fun arrives(chat: String, text: String?, from: Person = ana) =
        events.emit(Change.MessageReceived(chat, Message("m", from, 1, text), if (chat == "ana") "Ana" else chat))

    private suspend fun TestScope.listens() {
        backgroundScope.launch { announcer.tell { told += it } }
        session.open(null)
        runCurrent()
    }

    /** What was told since the last time, once there was time for it. */
    private fun TestScope.news(): List<News> {
        advanceTimeBy(1_100)
        runCurrent()
        return told.toList().also { told.clear() }
    }

    @Test
    fun messagesAreNewsUnlessTheirChatIsOnTheScreen() = runTest {
        listens()
        arrives("ana", "hi")
        arrives("pals", "hello", bo)
        assertEquals(listOf(News("ana", "Ana", "hi"), News("pals", "pals", "Bo: hello")), news())

        announcer.opened("ana")
        arrives("ana", "seen already")
        arrives("pals", "elsewhere")
        assertEquals(listOf("pals"), news().map { it.chatId })

        // Another chat opened before this one was gone from the screen.
        announcer.opened("pals")
        announcer.closed("ana")
        arrives("pals", "seen too")
        announcer.closed("pals")
        arrives("pals", "away again")
        assertEquals(listOf("Ana: away again"), news().map { it.text })
    }

    @Test
    fun nothingElseIsNews() = runTest {
        listens()
        events.emit(Change.ChatChanged("ana"))
        events.emit(Change.MetAgain(ana))
        arrives("ana", null)
        assertEquals(emptyList(), news())
    }

    @Test
    fun aChatOpenedMeanwhileIsntTold() = runTest {
        listens()
        arrives("pals", "first")
        runCurrent()
        arrives("ana", "waits its turn")
        announcer.opened("ana")
        assertEquals(listOf("pals"), news().map { it.chatId })
    }

    @Test
    fun manyMessagesAtOnceTellEachChatsLatest() = runTest {
        listens()
        repeat(10) { arrives("ana", "$it") }
        repeat(400) { arrives("pals", "$it") }
        val all = news()
        assertEquals(mapOf("ana" to "9", "pals" to "Ana: 399"), all.associate { it.chatId to it.text })
        assertEquals(true, all.size <= 4, "not one by one: ${all.size}")
    }
}

private fun nothing(): Messenger = Proxy.newProxyInstance(
    Messenger::class.java.classLoader,
    arrayOf(Messenger::class.java),
) { _, _, _ -> error("not used") } as Messenger
