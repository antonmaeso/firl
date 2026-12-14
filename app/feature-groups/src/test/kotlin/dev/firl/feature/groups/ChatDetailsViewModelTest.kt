package dev.firl.feature.groups

import dev.firl.domain.Chat
import dev.firl.domain.FirlProblem
import dev.firl.domain.Person
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension

@OptIn(ExperimentalCoroutinesApi::class)
class ChatDetailsViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "Bo", false)
    private val phone = FakeMessenger().apply {
        contacts += listOf(bo, ana)
        chats += Chat("1", "pals", listOf(me, ana), true)
    }

    @Test
    fun someoneCanBeAdded() = runTest(main.dispatcher) {
        val model = ChatDetailsViewModel(phone, "1", main.dispatcher)
        runCurrent()
        assertEquals(listOf(bo), model.ui.value.others)
        model.choose(true)
        model.add(bo)
        assertEquals(bo, model.ui.value.adding)
        runCurrent()
        assertNull(model.ui.value.adding)
        assertEquals(listOf(phone.me, ana, bo), model.ui.value.chat!!.members)
        assertTrue(model.ui.value.others.isEmpty())
    }

    @Test
    fun aRefusalSaysWhy() = runTest(main.dispatcher) {
        val model = ChatDetailsViewModel(phone, "1", main.dispatcher)
        runCurrent()
        phone.refuse = FirlProblem(FirlProblem.Kind.NOT_ALLOWED, "Ana and Bo haven't met")
        model.add(bo)
        runCurrent()
        assertEquals("Not allowed: Ana and Bo haven't met", model.ui.value.problem)
        assertNull(model.ui.value.adding)
        assertEquals(2, model.ui.value.chat!!.members.size)
    }

    @Test
    fun leavingIsConfirmedFirst() = runTest(main.dispatcher) {
        val model = ChatDetailsViewModel(phone, "1", main.dispatcher)
        runCurrent()
        model.leave()
        model.askToLeave(true)
        model.askToLeave(false)
        model.leave()
        runCurrent()
        assertTrue(model.ui.value.chat!!.active)
        model.askToLeave(true)
        model.leave()
        runCurrent()
        assertFalse(model.ui.value.chat!!.active)
    }
}
