package dev.firl.feature.chat

import dev.firl.domain.Change
import dev.firl.domain.Chat
import dev.firl.domain.ChatWaiting
import dev.firl.domain.Delivery
import dev.firl.domain.FirlProblem
import dev.firl.domain.Message
import dev.firl.domain.Person
import dev.firl.domain.Unsent
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.extension.RegisterExtension

@OptIn(ExperimentalCoroutinesApi::class)
class ChatViewModelsTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val ana = Person("bb", "contact-bb", false)

    private fun phoneWithAChat() = FakeMessenger().apply {
        contacts += ana
        chats += Chat("c1", "pals", listOf(me, ana), true)
        messages["c1"] = mutableListOf()
    }

    /** The chats screen said "You are me" after the welcome's name (Maestro `welcome`, 2026-12-16). */
    @Test
    fun theNameFromTheWelcomeIsShown() = runTest(main.dispatcher) {
        var ownName: String? = "Maestro"
        val model = ChatsViewModel(FakeMessenger(), { ownName }, main.dispatcher)
        runCurrent()
        assertEquals("Maestro", model.ui.value.name)
        ownName = null
        model.refresh()
        runCurrent()
        assertEquals(FakeMessenger().me.name, model.ui.value.name, "no name given: the core's")
    }

    @Test
    fun theListFollowsChanges() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = ChatsViewModel(phone, io = main.dispatcher)
        runCurrent()
        assertEquals(0, model.ui.value.contacts)
        phone.contacts += ana
        phone.chats += Chat("c1", "pals", listOf(phone.me, ana), true)
        phone.emit(Change.ChatAdded(phone.chats.last()))
        runCurrent()
        assertEquals(1, model.ui.value.contacts)
        assertEquals(listOf("pals"), model.ui.value.chats.map { it.name })
    }

    @Test
    fun sendingClearsTheDraftAndShowsTheMessage() = runTest(main.dispatcher) {
        val phone = phoneWithAChat()
        val model = ChatViewModel(phone, "c1", main.dispatcher)
        model.draftChanged("  see you at 6 ")
        model.send()
        runCurrent()
        assertEquals("", model.ui.value.draft)
        assertEquals(listOf("see you at 6"), model.ui.value.messages.map { it.text })
    }

    @Test
    fun onlyWhatIsOnTheScreenCountsAsRead() = runTest(main.dispatcher) {
        val phone = phoneWithAChat()
        fun arrives() = phone.chats.replaceAll { it.copy(unread = it.unread + 1) }
        arrives()
        val model = ChatViewModel(phone, "c1", main.dispatcher)
        runCurrent()
        assertEquals(1, phone.chats.single().unread, "not shown yet")
        model.shown(true)
        runCurrent()
        assertEquals(0, phone.chats.single().unread)
        arrives()
        phone.emit(Change.ChatChanged("c1"))
        runCurrent()
        assertEquals(0, phone.chats.single().unread, "arrived while looking")
        model.shown(false)
        arrives()
        phone.emit(Change.ChatChanged("c1"))
        runCurrent()
        assertEquals(1, phone.chats.single().unread, "arrived with the screen off")
    }

    @Test
    fun theListSaysWhatWasLastWritten() {
        val me = Person("aa", "me", true)
        val bo = Person("cc", "Bo", false)
        fun line(author: Person, text: String?, vararg others: Person, active: Boolean = true) =
            preview(Chat("c", "x", listOf(me, *others), active, Message("m", author, 1, text)))
        assertEquals("hi there", line(bo, "hi\n  there", bo))
        assertEquals("Bo: hi", line(bo, "hi", bo, ana))
        assertEquals("You: hi", line(me, "hi", bo))
        assertEquals("Waiting for its key", line(bo, null, bo, ana))
        assertEquals("You left this chat", line(bo, "hi", bo, active = false))
        assertEquals("No messages yet", preview(Chat("c", "x", listOf(me, bo), true)))
    }

    @Test
    fun aFailedSendKeepsTheDraft() = runTest(main.dispatcher) {
        val phone = phoneWithAChat().apply { refuse = FirlProblem(FirlProblem.Kind.CATCHING_UP, "behind") }
        val model = ChatViewModel(phone, "c1", main.dispatcher)
        model.draftChanged("hello")
        model.send()
        runCurrent()
        assertEquals("hello", model.ui.value.draft)
        assertEquals("Catching up, try again in a moment", model.ui.value.problem)
    }

    @Test
    fun aMessageThatCantGoYetIsShownAndCanBeTakenBack() = runTest(main.dispatcher) {
        val phone = phoneWithAChat().apply { sendsAs = Unsent.QUEUED }
        val model = ChatViewModel(phone, "c1", main.dispatcher)
        model.draftChanged("on the train")
        model.send()
        runCurrent()
        assertEquals("", model.ui.value.draft, "kept on the phone, not in the field")
        val queued = model.ui.value.messages.single()
        assertEquals(Unsent.QUEUED, queued.unsent)
        model.open(queued.id)
        assertEquals(queued, model.ui.value.openedMessage)
        model.discardOpened()
        runCurrent()
        assertEquals(emptyList(), model.ui.value.messages)
        assertNull(model.ui.value.opened)
    }

    @Test
    fun onlyOwnMessagesOpen() = runTest(main.dispatcher) {
        val phone = phoneWithAChat()
        phone.messages["c1"]!! += Message("m1", ana, 1, "hi")
        phone.messages["c1"]!! += Message("m2", phone.me, 2, "hey", Delivery(1, 1, listOf(ana)))
        val model = ChatViewModel(phone, "c1", main.dispatcher)
        runCurrent()
        model.open("m1")
        assertNull(model.ui.value.opened, "someone else's")
        model.open("m2")
        assertEquals(listOf(ana), model.ui.value.openedMessage?.delivery?.have)
        model.close()
        assertNull(model.ui.value.openedMessage)
    }

    @Test
    fun onlyThisChatsChangesAreRead() = runTest(main.dispatcher) {
        val phone = phoneWithAChat()
        val model = ChatViewModel(phone, "c1", main.dispatcher)
        runCurrent()
        phone.messages["c1"]!! += Message("m1", ana, 1, "hi")
        phone.emit(Change.ChatChanged("other"))
        runCurrent()
        assertEquals(emptyList(), model.ui.value.messages)
        phone.emit(Change.MessageReceived("c1", phone.messages["c1"]!!.last()))
        runCurrent()
        assertEquals(listOf("hi"), model.ui.value.messages.map { it.text })
    }

    private fun phoneWithAWaitingChat() = FakeMessenger().apply {
        contacts += ana
        chats += Chat("waiting-1", "pals", listOf(ana), true, waiting = ChatWaiting(sinceSecs = 5))
    }

    @Test
    fun aWaitingChatShowsWhyAndMovesOnOnceMade() = runTest(main.dispatcher) {
        val phone = phoneWithAWaitingChat()
        val model = ChatViewModel(phone, "waiting-1", main.dispatcher)
        runCurrent()
        assertEquals(ChatWaiting(5), model.ui.value.chat?.waiting)
        assertEquals("Waiting for their phones…", preview(phone.chats.single()))
        val made = phone.makeWaiting("waiting-1")
        phone.emit(Change.ChatChanged("waiting-1"))
        runCurrent()
        assertEquals(made.id, model.ui.value.madeId)
    }

    @Test
    fun aWaitingChatCanBeCancelled() = runTest(main.dispatcher) {
        val phone = phoneWithAWaitingChat()
        val model = ChatViewModel(phone, "waiting-1", main.dispatcher)
        runCurrent()
        model.cancelWaiting()
        runCurrent()
        assertTrue(model.ui.value.cancelled)
        assertTrue(phone.chats.isEmpty())
    }

    @Test
    fun aWaitingChatThatCantBeMadeSaysWhy() {
        val chat = Chat("waiting-1", "pals", listOf(ana), true, waiting = ChatWaiting(5, "Ana and Bo haven't met"))
        assertEquals("Can't be made: Ana and Bo haven't met", preview(chat))
    }

    /** K63: the field stops where the core would refuse. */
    @Test
    fun theDraftStopsAtTheLongestMessage() = runTest(main.dispatcher) {
        val model = ChatViewModel(phoneWithAChat(), "c1", main.dispatcher)
        model.draftChanged("a".repeat(MAX_MESSAGE_LENGTH + 5))
        assertEquals(MAX_MESSAGE_LENGTH, model.ui.value.draft.length)
    }

    /** The user (2026-12-18): the field stops after the 150th word. */
    @Test
    fun theDraftStopsAfter150Words() = runTest(main.dispatcher) {
        val model = ChatViewModel(phoneWithAChat(), "c1", main.dispatcher)
        val most = List(MAX_MESSAGE_WORDS) { "hi" }.joinToString(" ")
        model.draftChanged("$most there")
        assertEquals("$most ", model.ui.value.draft)
        model.draftChanged("  $most\n")
        assertEquals("  $most\n", model.ui.value.draft, "spaces alone don't count")
    }

    /** K120: the list says when the clock is behind, and why messages wait. */
    @Test
    fun aClockBehindIsShown() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = ChatsViewModel(phone, io = main.dispatcher)
        runCurrent()
        assertEquals(null, model.ui.value.clockBehindMinutes)
        phone.clockBehind = 3_601
        model.refresh()
        runCurrent()
        assertEquals(61, model.ui.value.clockBehindMinutes)
        assertEquals(
            "This phone's clock seems 61 minutes behind, so new messages wait until it's right. " +
                "Turn on automatic date and time in the phone's settings.",
            clockBehindText(61),
        )
        assertTrue(clockBehindText(180).contains("3 hours"))
    }
}
