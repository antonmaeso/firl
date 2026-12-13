package dev.firl.feature.meet

import dev.firl.domain.Change
import dev.firl.domain.FirlProblem
import dev.firl.domain.Person
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.extension.RegisterExtension

@OptIn(ExperimentalCoroutinesApi::class)
class MeetViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val ana = Person("bb", "contact-bb", false)

    @Test
    fun aFreshCodeIsShownBeforeTheOldOneExpires() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = MeetViewModel(phone, main.dispatcher)
        runCurrent()
        assertEquals("code-1", model.ui.value.myCode)
        advanceTimeBy(MeetViewModel.CODE_REFRESH_MS + 1)
        assertEquals("code-2", model.ui.value.myCode)
        assert(MeetViewModel.CODE_REFRESH_MS < 120_000)
    }

    @Test
    fun takingTheSecondCodeMeetsAtOnce() = runTest(main.dispatcher) {
        val phone = FakeMessenger().apply { codesOf["their"] = ana }
        val model = MeetViewModel(phone, main.dispatcher)
        model.scanned(" their ")
        runCurrent()
        assertEquals(listOf("their"), phone.taken)
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals("", model.ui.value.theirCode)
    }

    @Test
    fun takingTheFirstCodeWaitsForThem() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = MeetViewModel(phone, main.dispatcher)
        model.theirCodeChanged("first")
        model.take()
        runCurrent()
        assertEquals("Now let them take your code", model.ui.value.status)
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
    }

    @Test
    fun aBadCodeIsShown() = runTest(main.dispatcher) {
        val phone = FakeMessenger().apply { refuse = FirlProblem(FirlProblem.Kind.MEETING_FAILED, "code expired") }
        val model = MeetViewModel(phone, main.dispatcher)
        model.theirCodeChanged("old")
        model.take()
        runCurrent()
        assertEquals("Meeting failed: code expired", model.ui.value.problem)
        assertEquals("old", model.ui.value.theirCode, "kept, to fix or retry")
    }

    @Test
    fun goingBackFromTheCameraDoesNothing() = runTest(main.dispatcher) {
        val phone = FakeMessenger()
        val model = MeetViewModel(phone, main.dispatcher)
        model.scanned(null)
        runCurrent()
        assertEquals(emptyList(), phone.taken)
    }
}
