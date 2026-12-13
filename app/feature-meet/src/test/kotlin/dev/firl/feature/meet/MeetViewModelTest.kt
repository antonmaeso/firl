package dev.firl.feature.meet

import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import dev.firl.domain.Change
import dev.firl.domain.FirlProblem
import dev.firl.domain.Person
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.jupiter.api.AfterEach
import org.junit.jupiter.api.extension.RegisterExtension

@OptIn(ExperimentalCoroutinesApi::class)
class MeetViewModelTest {
    @JvmField @RegisterExtension val main = MainDispatcher(StandardTestDispatcher())

    private val ana = Person("bb", "contact-bb", false)
    private val store = ViewModelStore()

    /** Its code refresh never ends by itself: [meetTest] clears it. */
    private fun model(phone: FakeMessenger): MeetViewModel = ViewModelProvider.create(
        store,
        viewModelFactory { initializer { MeetViewModel(phone, main.dispatcher) } },
    )[MeetViewModel::class]

    /** Clears the models before `runTest` waits for the scheduler to go idle. */
    private fun meetTest(body: suspend TestScope.() -> Unit) = runTest(main.dispatcher) {
        try {
            body()
        } finally {
            store.clear()
        }
    }

    @AfterEach
    fun clear() = store.clear()

    @Test
    fun aFreshCodeIsShownBeforeTheOldOneExpires() = meetTest {
        val phone = FakeMessenger()
        val model = model(phone)
        runCurrent()
        assertEquals("code-1", model.ui.value.myCode)
        advanceTimeBy(MeetViewModel.CODE_REFRESH_MS + 1)
        assertEquals("code-2", model.ui.value.myCode)
        assert(MeetViewModel.CODE_REFRESH_MS < 120_000)
    }

    @Test
    fun takingTheSecondCodeMeetsAtOnce() = meetTest {
        val phone = FakeMessenger().apply { codesOf["their"] = ana }
        val model = model(phone)
        model.scanned(" their ")
        runCurrent()
        assertEquals(listOf("their"), phone.taken)
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals("", model.ui.value.theirCode)
    }

    @Test
    fun takingTheFirstCodeWaitsForThem() = meetTest {
        val phone = FakeMessenger()
        val model = model(phone)
        model.theirCodeChanged("first")
        model.take()
        runCurrent()
        assertEquals("Now let them take your code", model.ui.value.status)
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
    }

    @Test
    fun aBadCodeIsShown() = meetTest {
        val phone = FakeMessenger().apply { refuse = FirlProblem(FirlProblem.Kind.MEETING_FAILED, "code expired") }
        val model = model(phone)
        model.theirCodeChanged("old")
        model.take()
        runCurrent()
        assertEquals("Meeting failed: code expired", model.ui.value.problem)
        assertEquals("old", model.ui.value.theirCode, "kept, to fix or retry")
    }

    @Test
    fun goingBackFromTheCameraDoesNothing() = meetTest {
        val phone = FakeMessenger()
        val model = model(phone)
        model.scanned(null)
        runCurrent()
        assertEquals(emptyList(), phone.taken)
    }
}
