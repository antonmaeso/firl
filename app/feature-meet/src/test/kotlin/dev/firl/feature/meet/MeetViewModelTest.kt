package dev.firl.feature.meet

import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import dev.firl.domain.Change
import dev.firl.domain.FirlProblem
import dev.firl.domain.Person
import dev.firl.platform.TouchProblem
import dev.firl.testing.FakeMessenger
import dev.firl.testing.MainDispatcher
import org.junit.jupiter.api.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.CompletableDeferred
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
    fun theCodeStaysWhileTheyStillHaveToTakeIt() = meetTest {
        val model = model(FakeMessenger())
        runCurrent()
        advanceTimeBy(80_000)
        model.scanned("their")
        advanceTimeBy(30_000) // past the usual refresh, which would cancel the meeting
        assertEquals("code-1", model.ui.value.myCode)
        assertEquals("Now let them take your code", model.ui.value.status)
    }

    @Test
    fun whenTimeRunsOutBothAreToldToStartAgain() = meetTest {
        val model = model(FakeMessenger())
        model.scanned("their")
        runCurrent()
        assertEquals(110, model.ui.value.secondsLeft)
        advanceTimeBy(60_001)
        assertEquals(50, model.ui.value.secondsLeft)
        advanceTimeBy(60_000)
        assertEquals("code-2", model.ui.value.myCode)
        assertEquals(null, model.ui.value.status)
        assertEquals(null, model.ui.value.secondsLeft)
        assertEquals("Time ran out: start again on both phones", model.ui.value.problem)
    }

    @Test
    fun aMeetingUsesTheCodeUpSoTheNextPersonGetsANewOne() = meetTest {
        val phone = FakeMessenger().apply { codesOf["their"] = ana }
        val model = model(phone)
        runCurrent()
        model.scanned("their")
        runCurrent()
        assertEquals("code-2", model.ui.value.myCode)
        model.scanned("someone else's")
        runCurrent()
        phone.emit(Change.ContactAdded(Person("cc", "contact-cc", false)))
        runCurrent()
        assertEquals("code-3", model.ui.value.myCode)
        assertEquals("Met contact-cc", model.ui.value.status)
        assertEquals(null, model.ui.value.secondsLeft)
    }

    @Test
    fun whenBothTakeAtOnceTheMeetingStillCounts() = meetTest {
        val phone = FakeMessenger().apply { meetWaits = CompletableDeferred() }
        val model = model(phone)
        model.scanned("their")
        runCurrent()
        // Theirs got here first; this phone's own try then finds nothing to do.
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        phone.meetWaits!!.complete(Unit)
        advanceTimeBy(120_001)
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals(null, model.ui.value.secondsLeft)
        assertEquals(null, model.ui.value.problem)
    }

    // Meeting by touch (ADR 0037).

    private val bo = Person("cc", "contact-cc", false)
    private fun hexPhone() = FakeMessenger().apply {
        codeText = { "%04x".format(it) }
        ownerOf["beef"] = ana
        ownerOf["beef01"] = ana
        ownerOf["cafe"] = bo
    }
    private fun bytes(hex: String) = hex.hexToByteArray()

    /** 🔒 A touch alone takes nothing: the person has to confirm. */
    @Test
    fun aTouchAsksFirst() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        runCurrent()
        assertEquals("0002", model.codeForTouch()?.toHexString(), "a fresh code for every touch")
        model.touched(bytes("beef"))
        runCurrent()
        assertEquals(ana, model.ui.value.confirm)
        assertEquals(phone.me.firstName, model.ui.value.myName)
        assertEquals(110, model.ui.value.secondsLeft)
        assertEquals(emptyList(), phone.taken)
        assertEquals("0002", model.codeForTouch()?.toHexString(), "the same one while they may still need it")
        model.confirm()
        runCurrent()
        assertEquals(listOf("beef"), phone.taken)
        assertEquals(null, model.ui.value.confirm)
        assertEquals(ana, model.ui.value.waitingFor)
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals(null, model.ui.value.secondsLeft)
    }

    /** The screen's three steps: touch, confirm, finish. */
    @Test
    fun theStepsFollowTheMeeting() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        runCurrent()
        assertEquals(MeetStep.TOUCH, model.ui.value.step)
        model.touched(bytes("beef"))
        runCurrent()
        assertEquals(MeetStep.CONFIRM, model.ui.value.step)
        model.confirm()
        assertEquals(MeetStep.FINISH, model.ui.value.step, "at once, while the code is on its way")
        runCurrent()
        assertEquals(MeetStep.FINISH, model.ui.value.step)
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals(ana, model.ui.value.met)
        assertEquals(null, model.ui.value.waitingFor)
        assertEquals(MeetStep.FINISH, model.ui.value.step)
        model.touched(bytes("cafe")) // the next person
        runCurrent()
        assertEquals(bo, model.ui.value.confirm)
        assertEquals(null, model.ui.value.met)
        assertEquals(MeetStep.CONFIRM, model.ui.value.step)
    }

    @Test
    fun waitingEndsWithTheCode() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        model.touched(bytes("beef"))
        runCurrent()
        model.confirm()
        runCurrent()
        advanceTimeBy(120_001)
        assertEquals(MeetStep.TOUCH, model.ui.value.step)
        assertEquals("Time ran out: start again on both phones", model.ui.value.problem)
    }

    @Test
    fun aFailedConfirmGoesBackToTouching() = meetTest {
        val phone = hexPhone().apply { refuse = FirlProblem(FirlProblem.Kind.MEETING_FAILED, "code expired") }
        val model = model(phone)
        model.touched(bytes("beef"))
        runCurrent()
        model.confirm()
        runCurrent()
        assertEquals(MeetStep.TOUCH, model.ui.value.step)
        assertEquals("Meeting failed: code expired", model.ui.value.problem)
    }

    /** Meeting by code says so on the code screen; the steps are for touching. */
    @Test
    fun meetingByCodeHasNoSteps() = meetTest {
        val phone = hexPhone().apply { codesOf["beef"] = ana }
        val model = model(phone)
        model.theirCodeChanged("beef")
        model.take()
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals(null, model.ui.value.met)
        assertEquals(MeetStep.TOUCH, model.ui.value.step)
    }

    @Test
    fun confirmingSecondMeetsAtOnce() = meetTest {
        val phone = hexPhone().apply { codesOf["beef"] = ana }
        val model = model(phone)
        model.touched(bytes("beef"))
        runCurrent()
        model.confirm()
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
    }

    /** 🔒 Someone else can't change who is on the screen just before the tap. */
    @Test
    fun anotherTouchCantSwapThePerson() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        model.touched(bytes("beef"))
        runCurrent()
        model.touched(bytes("cafe"))
        runCurrent()
        assertEquals(ana, model.ui.value.confirm)
        model.confirm()
        runCurrent()
        model.touched(bytes("cafe"))
        runCurrent()
        assertEquals(null, model.ui.value.confirm, "nor while waiting for the first one")
        assertEquals(listOf("beef"), phone.taken)
    }

    /** They started again, so their code is new; a mere second touch changes nothing. */
    @Test
    fun theSamePersonMayTouchAgain() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        model.touched(bytes("beef"))
        runCurrent()
        model.confirm()
        runCurrent()
        model.touched(bytes("beef"))
        runCurrent()
        assertEquals(ana, model.ui.value.waitingFor)
        model.touched(bytes("beef01"))
        runCurrent()
        assertEquals(ana, model.ui.value.confirm)
        model.confirm()
        runCurrent()
        assertEquals(listOf("beef", "beef01"), phone.taken)
    }

    /** 🔒 Saying no takes nothing, and the code they were given is dead. */
    @Test
    fun notThemDropsIt() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        runCurrent()
        model.codeForTouch()
        model.touched(bytes("beef"))
        runCurrent()
        model.notThem()
        runCurrent()
        assertEquals(null, model.ui.value.confirm)
        assertEquals(null, model.ui.value.secondsLeft)
        assertEquals("0003", model.ui.value.myCode)
        model.confirm() // a late tap
        runCurrent()
        assertEquals(emptyList(), phone.taken)
    }

    /** K43: meeting a contact again ends the wait too. */
    @Test
    fun meetingAgainIsSeenByWhoConfirmedFirst() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        model.touched(bytes("beef"))
        runCurrent()
        model.confirm()
        runCurrent()
        phone.emit(Change.MetAgain(ana))
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals(null, model.ui.value.secondsLeft)
    }

    @Test
    fun askingEndsWithTheCode() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        model.touched(bytes("beef"))
        runCurrent()
        advanceTimeBy(120_001)
        assertEquals(null, model.ui.value.confirm)
        assertEquals("Time ran out: start again on both phones", model.ui.value.problem)
        assertEquals(emptyList(), phone.taken)
    }

    @Test
    fun startTouchListensAgainWithAFreshCode() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        runCurrent()
        model.touchFailed(TouchProblem.BROKEN)
        val before = model.ui.value
        model.startTouch()
        runCurrent()
        val after = model.ui.value
        assertEquals(before.touchAttempt + 1, after.touchAttempt, "NFC listens again")
        assertEquals(null, after.problem)
        assertEquals("Ready: hold the phones back to back now", after.status)
        assert(after.myCode != before.myCode) { "a fresh code: the full time to confirm" }
        model.touchFailed(TouchProblem.BROKEN)
        assertEquals(null, model.ui.value.status, "the problem replaces it")
    }

    /** 🔒 Start touch mustn't cancel a meeting under way with a new code. */
    @Test
    fun startTouchKeepsTheCodeWhileAMeetingIsUnderWay() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        runCurrent()
        model.theirCodeChanged("first")
        model.take()
        runCurrent()
        val code = model.ui.value.myCode
        model.startTouch()
        runCurrent()
        assertEquals(code, model.ui.value.myCode)
        assertEquals(1, model.ui.value.touchAttempt)
    }

    @Test
    fun aTouchThatGaveNothingSaysWhatToDo() = meetTest {
        val phone = hexPhone()
        val model = model(phone)
        runCurrent()
        model.touchFailed(TouchProblem.BROKEN)
        assertEquals("Too quick: touch again and hold still", model.ui.value.problem)
        model.touchFailed(TouchProblem.NOT_READY)
        assertEquals("Open “Meet someone” on the other phone too", model.ui.value.problem)
        model.touched(bytes("0bad"))
        runCurrent()
        assertEquals("Meeting failed: not a meeting code", model.ui.value.problem)
        assertEquals(null, model.ui.value.confirm)
        model.touched(bytes("beef"))
        runCurrent()
        model.touchFailed(TouchProblem.BROKEN)
        assertEquals(null, model.ui.value.problem, "they have each other's code already")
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
