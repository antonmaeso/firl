package dev.firl.feature.recovery

import dev.firl.domain.LostPhone
import dev.firl.domain.Person
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.extension.RegisterExtension
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

@OptIn(ExperimentalCoroutinesApi::class)
class LostPhoneViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val old = Person("aa01", "Sam", false)
    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "unknown-cc", false)
    private val cy = Person("dd", "unknown-dd", false)
    private val di = Person("ee", "unknown-ee", false)
    private val phone = FakeMessenger().apply { contacts += ana }
    private val lost = LostPhone(old, listOf(ana, bo, cy, di), needed = 3, vouchers = emptyList(), signed = emptyList(), done = false)

    @Test
    fun beforeAFriendSaysWhoseItIsThereIsNothingToChoose() = runTest(main.dispatcher) {
        val model = LostPhoneViewModel(phone, main.dispatcher)
        runCurrent()
        assertNull(model.ui.value.lost)
        // The screen watches; a friend vouched at the meeting: seen at the next look.
        backgroundScope.launch { model.watch() }
        phone.lost = lost
        advanceTimeBy(3_100)
        assertEquals(lost, model.ui.value.lost)
        assertEquals(setOf(ana.id), model.ui.value.ticked, "the friends met are ticked")
    }

    @Test
    fun enoughFriendsAreChosenThenAsked() = runTest(main.dispatcher) {
        phone.lost = lost
        val model = LostPhoneViewModel(phone, main.dispatcher)
        runCurrent()
        model.toggle(bo.id)
        assertFalse(model.ui.value.canChoose, "two of the three needed")
        model.toggle(cy.id)
        model.choose()
        runCurrent()
        assertEquals(listOf(ana.id, bo.id, cy.id).toSet(), phone.lost?.vouchers?.toSet())
        assertTrue(model.ui.value.chosen)
        model.ask()
        runCurrent()
        assertEquals(1, phone.asked)
    }
}
