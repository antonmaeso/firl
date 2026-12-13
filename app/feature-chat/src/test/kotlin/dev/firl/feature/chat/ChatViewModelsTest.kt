package dev.firl.feature.chat

import dev.firl.domain.Change
import dev.firl.domain.Chat
import dev.firl.domain.FirlProblem
import dev.firl.domain.Message
import dev.firl.domain.Person
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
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

    @Test
    fun theListFollowsChanges() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = ChatsViewModel(phone, main.dispatcher)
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
}
