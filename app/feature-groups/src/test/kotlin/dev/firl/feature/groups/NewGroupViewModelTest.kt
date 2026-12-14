package dev.firl.feature.groups

import dev.firl.domain.FirlProblem
import dev.firl.domain.Person
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.extension.RegisterExtension

@OptIn(ExperimentalCoroutinesApi::class)
class NewGroupViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "bo", false)

    @Test
    fun aChatWithoutANameIsNamedAfterThePeople() = runTest(main.dispatcher) {
        val phone = FakeMessenger().apply { contacts += listOf(bo, ana) }
        val model = NewGroupViewModel(phone, main.dispatcher)
        runCurrent()
        assertEquals(listOf("Ana", "bo"), model.ui.value.contacts.map { it.name })
        model.toggle("cc")
        model.toggle("bb")
        model.create()
        runCurrent()
        val chat = phone.chats.single()
        assertEquals("Ana, bo", chat.name)
        assertEquals(listOf(""), phone.namesSent, "my names for people stay here")
        assertEquals(setOf("aa", "bb", "cc"), chat.members.map { it.id }.toSet())
        assertEquals(chat.id, model.ui.value.createdId)
    }

    @Test
    fun aRefusalIsShown() = runTest(main.dispatcher) {
        val phone = FakeMessenger().apply {
            contacts += listOf(ana, bo)
            refuse = FirlProblem(FirlProblem.Kind.NOT_ALLOWED, "Ana and bo haven't met")
        }
        val model = NewGroupViewModel(phone, main.dispatcher)
        runCurrent()
        model.toggle("bb")
        model.toggle("cc")
        model.nameChanged("trip")
        model.create()
        runCurrent()
        assertEquals("Not allowed: Ana and bo haven't met", model.ui.value.problem)
        assertNull(model.ui.value.createdId)
    }

    @Test
    fun untickingWorks() = runTest(main.dispatcher) {
        val model = NewGroupViewModel(FakeMessenger().apply { contacts += ana }, main.dispatcher)
        model.toggle("bb")
        model.toggle("bb")
        assertEquals(emptySet(), model.ui.value.chosen)
    }
}
