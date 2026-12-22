package dev.firl.feature.contacts

import dev.firl.domain.Change
import dev.firl.domain.Chat
import dev.firl.domain.MailWith
import dev.firl.domain.Person
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension

@OptIn(ExperimentalCoroutinesApi::class)
class PeopleViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "bo", false)

    @Test
    fun everyoneMetByNameWithSharedChats() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        phone.contacts += listOf(bo, ana)
        phone.chats += Chat("1", "pals", listOf(phone.me, ana), true)
        phone.chats += Chat("2", "left", listOf(ana, bo), false)
        val model = PeopleViewModel(phone, main.dispatcher)
        runCurrent()
        assertEquals(listOf(Friend(ana, 1), Friend(bo, 0)), model.ui.value.friends)
    }

    @Test
    fun whoAsksToHaveMailHeldIsShown() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        phone.contacts += listOf(ana, bo)
        val model = PeopleViewModel(phone, main.dispatcher)
        runCurrent()
        phone.mail[bo.id] = MailWith(asksMe = true)
        phone.emit(Change.MailChanged(bo))
        runCurrent()
        assertEquals(listOf(Friend(ana, 0), Friend(bo, 0, asksToHold = true)), model.ui.value.friends)
    }

    @Test
    fun someoneNewShowsUp() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = PeopleViewModel(phone, main.dispatcher)
        runCurrent()
        assertEquals(emptyList(), model.ui.value.friends)
        phone.contacts += ana
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals(listOf(Friend(ana, 0)), model.ui.value.friends)
    }
}
