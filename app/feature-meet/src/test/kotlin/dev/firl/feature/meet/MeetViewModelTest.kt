package dev.firl.feature.meet

import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue
import dev.firl.domain.DebugLog
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import dev.firl.domain.Change
import dev.firl.domain.Emoji
import dev.firl.domain.FirlProblem
import dev.firl.domain.Meeting
import dev.firl.domain.MeetingState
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
    private fun model(phone: FakeMessenger, debug: DebugLog? = null): MeetViewModel = ViewModelProvider.create(
        store,
        viewModelFactory { initializer { MeetViewModel(phone, main.dispatcher, debug = debug) } },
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

    // Meeting by touch (ADR 0037, 0045).

    private val bo = Person("cc", "contact-cc", false)
    private val emoji = listOf(Emoji("🐶", "Dog"), Emoji("🔑", "Key"), Emoji("🌙", "Moon"), Emoji("🚀", "Rocket"))
    private fun shows(who: Person, id: Long = 1) = Meeting(id, who, emoji, MeetingState.COMPARING)
    private fun touchPhone(who: Person = ana) = FakeMessenger().apply { touchShows = shows(who) }
    private val theirs = byteArrayOf(7)

    /** 🔒 A touch alone keeps nothing: the person compares the emoji and confirms. */
    @Test
    fun aTouchShowsTheEmojiAndAsks() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        runCurrent()
        assertEquals(listOf(1), model.codeForTouch()?.map { it.toInt() }, "a fresh touch every time")
        assertEquals(listOf(2), model.codeForTouch()?.map { it.toInt() })
        model.touched(theirs)
        runCurrent()
        assertEquals(ana, model.ui.value.confirm)
        assertEquals(emoji, model.ui.value.meeting?.emoji)
        assertEquals(phone.me.firstName, model.ui.value.myName)
        assertEquals(MeetStep.CONFIRM, model.ui.value.step)
        assertEquals(emptyList(), phone.contacts)
        assertEquals(null, model.codeForTouch(), "🔒 no other touch while comparing")
        model.confirm()
        assertEquals(MeetStep.FINISH, model.ui.value.step, "at once, while it is on its way")
        runCurrent()
        assertEquals(listOf("touched", "confirm"), phone.meetingCalls)
        assertEquals(ana, model.ui.value.waitingFor)
        assertEquals(null, model.codeForTouch(), "🔒 nor while waiting for their Confirm")
        model.touched(theirs)
        runCurrent()
        assertEquals(listOf("touched", "confirm"), phone.meetingCalls, "🔒 a second touch starts no second meeting")
        phone.shown = phone.shown!!.copy(state = MeetingState.MET)
        phone.emit(Change.MeetingChanged)
        phone.emit(Change.ContactAdded(ana))
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals(ana, model.ui.value.met)
        assertEquals(MeetStep.FINISH, model.ui.value.step)
    }

    /** When the other phone dials, the emoji arrive with an event. */
    @Test
    fun theOtherPhonesHandshakeShowsTheEmojiToo() = meetTest {
        val phone = FakeMessenger()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        assertEquals(null, model.ui.value.confirm)
        phone.shown = shows(ana)
        phone.emit(Change.MeetingChanged)
        runCurrent()
        assertEquals(ana, model.ui.value.confirm)
        assertEquals(emoji, model.ui.value.meeting?.emoji)
    }

    @Test
    fun confirmingSecondMeetsAtOnce() = meetTest {
        val phone = touchPhone().apply { confirmCompletes = ana }
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        model.confirm()
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals(ana, model.ui.value.met)
    }

    /** 🔒 "Not them" tells the other phone, keeps nothing, and a late tap does nothing. */
    @Test
    fun notThemCancelsIt() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        val attempt = model.ui.value.touchAttempt
        model.notThem()
        runCurrent()
        assertEquals(attempt + 1, model.ui.value.touchAttempt, "a fresh attempt: Bluetooth swaps once per attempt")
        assertEquals(null, model.ui.value.confirm)
        assertEquals(null, model.ui.value.meeting)
        assertEquals(MeetStep.TOUCH, model.ui.value.step)
        model.confirm() // a late tap
        runCurrent()
        assertEquals(listOf("touched", "cancel"), phone.meetingCalls)
        phone.emit(Change.MeetingChanged) // its own cancel, reported back
        runCurrent()
        assertEquals(null, model.ui.value.problem)
    }

    /** 🔒 ADR 0068 point 14: phones still held together don't ask again about someone just refused. */
    @Test
    fun afterNotThemItWaitsForStartTouch() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        assertFalse(model.ui.value.paused, "listens as soon as the screen opens")
        model.touched(theirs)
        runCurrent()
        model.notThem()
        runCurrent()
        assertTrue(model.ui.value.paused)
        assertEquals(null, model.codeForTouch(), "gives nothing to a phone held close")
        model.touched(theirs) // one that was still on its way
        runCurrent()
        assertEquals(listOf("touched", "cancel"), phone.meetingCalls)
        model.startTouch()
        assertFalse(model.ui.value.paused)
        assertNotNull(model.codeForTouch())
    }

    /** 🔒 The same on the phone that was told no: its message stays until the person goes on. */
    @Test
    fun afterTheirNotThemItWaitsToo() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        phone.shown = phone.shown!!.copy(state = MeetingState.CANCELLED)
        phone.emit(Change.MeetingChanged)
        runCurrent()
        assertTrue(model.ui.value.paused)
        assertEquals(null, model.codeForTouch())
        assertNotNull(model.ui.value.problem)
        model.startTouch()
        assertFalse(model.ui.value.paused)
        assertEquals(null, model.ui.value.problem)
    }

    /** K91: leaving the screen with the emoji shown tells the other phone. */
    @Test
    fun leavingBeforeConfirmingCancelsIt() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        store.clear()
        runCurrent()
        assertEquals(listOf("touched", "cancel"), phone.meetingCalls)
    }

    /** Leaving after confirming keeps it: the other's confirm completes it. */
    @Test
    fun leavingAfterConfirmingKeepsIt() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        model.confirm()
        runCurrent()
        store.clear()
        runCurrent()
        assertEquals(listOf("touched", "confirm"), phone.meetingCalls)
    }

    /** K91: a confirm that didn't get through offers Confirm again, even once the core waits. */
    @Test
    fun aConfirmLostOnTheNetworkCanBeSentAgain() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        phone.refuse = FirlProblem(FirlProblem.Kind.MEETING_FAILED, "unreachable")
        model.confirm()
        runCurrent()
        phone.shown = phone.shown!!.copy(state = MeetingState.WAITING_FOR_THEM)
        phone.emit(Change.MeetingChanged)
        runCurrent()
        assertEquals(ana, model.ui.value.confirm, "Confirm again")
        assertEquals(MeetStep.CONFIRM, model.ui.value.step)
        phone.refuse = null
        model.confirm()
        runCurrent()
        assertEquals(ana, model.ui.value.waitingFor)
        assertEquals(listOf("touched", "confirm"), phone.meetingCalls, "the refused one isn't counted")
    }

    /** 🔒 The other person said "not them" (or saw other emoji): this screen says so. */
    @Test
    fun theirNotThemEndsItHere() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        model.confirm()
        runCurrent()
        phone.shown = phone.shown!!.copy(state = MeetingState.CANCELLED)
        phone.emit(Change.MeetingChanged)
        runCurrent()
        assertEquals(MeetStep.TOUCH, model.ui.value.step)
        assertEquals("contact-bb said it isn't you, or the emoji differed. Nothing was kept.", model.ui.value.problem)
        assertEquals(emptyList(), phone.contacts)
    }

    @Test
    fun aMeetingNotConfirmedInTimeEnds() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        phone.shown = phone.shown!!.copy(state = MeetingState.EXPIRED)
        advanceTimeBy(MeetViewModel.TICK_MS + 1)
        assertEquals(MeetStep.TOUCH, model.ui.value.step)
        assertEquals("Time ran out: touch again", model.ui.value.problem)
        assertEquals(1, model.ui.value.touchAttempt, "a fresh attempt, so Bluetooth can swap again")
    }

    /** A failed handshake goes to the debug log (its kind, never its reason) and starts a fresh attempt. */
    @Test
    fun aFailedTouchIsNotedAndTriedAgain() = meetTest {
        val phone = touchPhone().apply { refuse = FirlProblem(FirlProblem.Kind.MEETING_FAILED, "zebrafish42") }
        val debug = DebugLog(null)
        val model = model(phone, debug)
        model.touched(theirs)
        runCurrent()
        val out = debug.export()
        assertTrue("TOUCH_FAILED MEETING_FAILED" in out, out)
        assertFalse("zebrafish42" in out, out)
        assertEquals(1, model.ui.value.touchAttempt)
    }

    @Test
    fun aFailedConfirmCanBeTriedAgain() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        phone.refuse = FirlProblem(FirlProblem.Kind.MEETING_FAILED, "couldn't reach the other phone")
        model.confirm()
        runCurrent()
        assertEquals(MeetStep.CONFIRM, model.ui.value.step)
        assertEquals("Meeting failed: couldn't reach the other phone", model.ui.value.problem)
        phone.refuse = null
        phone.confirmCompletes = ana
        model.confirm()
        runCurrent()
        assertEquals(ana, model.ui.value.met)
    }

    /** 🔒 Someone else can't change who is on the screen just before the tap. */
    @Test
    fun anotherTouchCantSwapThePerson() = meetTest {
        val phone = touchPhone()
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        phone.touchShows = shows(bo, id = 2)
        model.touched(theirs)
        runCurrent()
        assertEquals(ana, model.ui.value.confirm)
        assertEquals(listOf("touched"), phone.meetingCalls)
    }

    /** After a meeting, the next person can touch. */
    @Test
    fun theNextPersonCanTouch() = meetTest {
        val phone = touchPhone().apply { confirmCompletes = ana }
        val model = model(phone)
        model.touched(theirs)
        runCurrent()
        model.confirm()
        runCurrent()
        assertEquals(ana, model.ui.value.met)
        phone.touchShows = shows(bo, id = 2)
        model.touched(theirs)
        runCurrent()
        assertEquals(bo, model.ui.value.confirm)
        assertEquals(null, model.ui.value.met)
        assertEquals(MeetStep.CONFIRM, model.ui.value.step)
    }

    /** Meeting by code says so on the code screen; the steps are for touching. */
    @Test
    fun meetingByCodeHasNoSteps() = meetTest {
        val phone = FakeMessenger().apply { codesOf["beef"] = ana }
        val model = model(phone)
        model.theirCodeChanged("beef")
        model.take()
        runCurrent()
        assertEquals("Met contact-bb", model.ui.value.status)
        assertEquals(null, model.ui.value.met)
        assertEquals(MeetStep.TOUCH, model.ui.value.step)
    }

    @Test
    fun startTouchListensAgain() = meetTest {
        val model = model(FakeMessenger())
        runCurrent()
        model.touchFailed(TouchProblem.BROKEN)
        val before = model.ui.value
        model.startTouch()
        runCurrent()
        val after = model.ui.value
        assertEquals(before.touchAttempt + 1, after.touchAttempt, "NFC listens again")
        assertEquals(null, after.problem)
        assertEquals("Ready: hold the phones back to back now", after.status)
        model.touchFailed(TouchProblem.BROKEN)
        assertEquals(null, model.ui.value.status, "the problem replaces it")
    }

    /** 🔒 Start touch mustn't cancel a meeting by code under way with a new code. */
    @Test
    fun startTouchKeepsTheCodeWhileAMeetingIsUnderWay() = meetTest {
        val phone = FakeMessenger()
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
        val phone = FakeMessenger()
        val model = model(phone)
        runCurrent()
        model.touchFailed(TouchProblem.BROKEN)
        assertEquals("Too quick: touch again and hold still", model.ui.value.problem)
        model.touchFailed(TouchProblem.NOT_READY)
        assertEquals("Open “Meet someone” on the other phone too", model.ui.value.problem)
        phone.refuse = FirlProblem(FirlProblem.Kind.MEETING_FAILED, "the touch expired: touch again")
        model.touched(theirs)
        runCurrent()
        assertEquals("Meeting failed: the touch expired: touch again", model.ui.value.problem)
        assertEquals(null, model.ui.value.confirm)
        phone.refuse = null
        phone.touchShows = shows(ana)
        model.touched(theirs)
        runCurrent()
        model.touchFailed(TouchProblem.BROKEN)
        assertEquals(null, model.ui.value.problem, "they met by this touch already")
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

    /** ADR 0070: a release build meets by touch only; codes neither show nor work. */
    @Test
    fun aReleaseBuildHasNoCodes() = meetTest {
        val phone = touchPhone().apply { meetsByCode = false; codesOf["their"] = ana }
        val model = model(phone)
        runCurrent()
        assertEquals(false, model.ui.value.byCode)
        assertEquals(null, model.ui.value.myCode)
        assertEquals(0, phone.codes)
        model.scanned("their")
        model.theirCodeChanged("their")
        model.take()
        runCurrent()
        assertEquals(emptyList(), phone.taken)
        assertEquals(emptyList(), phone.contacts)
        model.touched(theirs)
        runCurrent()
        assertEquals(ana, model.ui.value.confirm, "touch still works")
    }

    @Test
    fun aDevBuildMeetsByCode() = meetTest {
        val model = model(FakeMessenger())
        runCurrent()
        assertEquals(true, model.ui.value.byCode)
    }
}
