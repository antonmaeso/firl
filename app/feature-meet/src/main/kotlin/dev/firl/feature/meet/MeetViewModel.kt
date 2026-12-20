package dev.firl.feature.meet

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.FirlProblem
import dev.firl.domain.DebugLog
import dev.firl.domain.DebugEvent
import dev.firl.domain.Change
import dev.firl.domain.Meeting
import dev.firl.domain.MeetingState
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.domain.forPeople
import dev.firl.platform.TouchProblem
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** How far a meeting by touch is. */
enum class MeetStep { TOUCH, CONFIRM, FINISH }

/** What the meeting screen shows. */
data class MeetState(
    val myCode: String? = null,
    val theirCode: String = "",
    val busy: Boolean = false,
    val status: String? = null,
    /** Touched this person: is it them? Nothing is kept until [MeetViewModel.confirm]. */
    val confirm: Person? = null,
    /** The meeting by touch on the screen, with the emoji both phones must show (ADR 0045). */
    val meeting: Meeting? = null,
    /** Confirmed this person, who may still have to confirm us. */
    val waitingFor: Person? = null,
    /** Met this person by touch, just now. */
    val met: Person? = null,
    /** What the other phone calls this one's owner, to compare. */
    val myName: String = "",
    /** Got theirs, and the meeting isn't done: about how long there still is. */
    val secondsLeft: Int? = null,
    val problem: String? = null,
    /** Goes up each time the person taps Start touch: the phone listens again from scratch. */
    val touchAttempt: Int = 0,
    /** A meeting was refused, here or there: nothing listens until the person taps Start touch (ADR 0068 point 14). */
    val paused: Boolean = false,
    /** This build meets by code too (dev builds only, ADR 0033, 0070). */
    val byCode: Boolean = false,
) {
    val step: MeetStep
        get() = when {
            confirm != null -> MeetStep.CONFIRM
            waitingFor != null || met != null -> MeetStep.FINISH
            else -> MeetStep.TOUCH
        }
}

/**
 * Meeting in person. By touch (ADR 0045): the touch swaps two short
 * payloads, the core runs the handshake over the internet, both screens
 * show the same emoji, and each person confirms; whoever confirms second
 * completes it for both.
 *
 * Dev builds also meet by code, shown as QR or pasted (ADR 0033), when the
 * [Messenger] has [Messenger.byCode] (release builds don't, ADR 0070): both
 * phones take each other's code; whoever is second completes it. The core
 * holds one such meeting at a time: a new code cancels a half-finished one,
 * so once this phone took theirs, its own code stays until it expires.
 */
class MeetViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    /** Outlives the screen: telling the other phone when it is left (K91). */
    private val outlive: CoroutineScope = CoroutineScope(SupervisorJob() + io),
    /** Where a failed touch is noted, without content (ADR 0081). */
    private val debug: DebugLog? = null,
) : ViewModel() {
    /** This phone's confirm didn't get to the other phone: offer Confirm again (K91). */
    private var confirmFailed = false

    /** Meeting by code: null in release builds. */
    private val byCode = messenger.byCode

    private val state = MutableStateFlow(MeetState(byCode = byCode != null))

    /** The screen's state. */
    val ui: StateFlow<MeetState> = state.asStateFlow()

    /** How long ago the code on the screen was made. */
    @Volatile private var codeAge = 0L

    /** One new code at a time: a touch asks for one on its own thread. */
    private val making = Any()

    /** Who the meeting by touch on the screen is with. */
    private var touchedBy: Person? = null

    /** A meeting this phone's owner said "not them" to: its news is old. */
    private var dismissed: Long? = null

    /** The meeting under way was finished from their side. */
    private var theyFinishedIt = false

    init {
        viewModelScope.launch {
            val me = withContext(io) { messenger.me() }
            state.update { it.copy(myName = me.firstName) }
            newCode()
            while (true) {
                delay(TICK_MS)
                codeAge += TICK_MS
                refreshOrCountDown()
            }
        }
        viewModelScope.launch {
            messenger.changes.collect { if (it == Change.MeetingChanged) refreshMeeting() }
        }
        viewModelScope.launch {
            messenger.changes.mapNotNull { it.metPerson() }.collect { person ->
                val waiting = state.value.busy || state.value.secondsLeft != null
                met(person)
                if (waiting) {
                    theyFinishedIt = true
                    newCode() // the meeting used this one up
                }
            }
        }
    }

    private fun secondsLeft() = ((CODE_KEPT_MS - codeAge) / 1000).toInt()

    private suspend fun refreshOrCountDown() {
        val now = state.value
        if (now.meeting != null) refreshMeeting() // it may have run out
        when {
            // Their code is on its way: a new one here would cancel that.
            now.busy -> {}
            now.secondsLeft == null -> if (codeAge >= CODE_REFRESH_MS) newCode(onlyIfOld = true)
            codeAge < CODE_KEPT_MS -> state.update { it.copy(secondsLeft = secondsLeft()) }
            else -> {
                state.update {
                    it.copy(
                        confirm = null,
                        waitingFor = null,
                        status = null,
                        secondsLeft = null,
                        problem = "Time ran out: start again on both phones",
                    )
                }
                newCode()
            }
        }
    }

    private fun met(person: Person) = state.update {
        it.copy(
            status = "Met ${person.name}",
            confirm = null,
            waitingFor = null,
            met = person.takeIf { p -> p.id == touchedBy?.id },
            secondsLeft = null,
            problem = null,
        )
    }

    private suspend fun newCode(onlyIfOld: Boolean = false) {
        if (byCode == null) return
        withContext(io) {
            synchronized(making) {
                // A touch may have made one, and given it away, just now.
                if (!onlyIfOld || codeAge >= CODE_REFRESH_MS) makeCode()
            }
        }
    }

    private fun makeCode(): String? = try {
        byCode?.meetCode()?.also { code ->
            codeAge = 0
            state.update { it.copy(myCode = code) }
        }
    } catch (e: Exception) {
        state.update { it.copy(problem = e.forPeople()) }
        null
    }

    /**
     * What a phone touching this one gets, on any thread: a fresh touch
     * each time. Null refuses the touch: while emoji are being compared,
     * the person on the screen can't change (the core refuses too), and
     * after a refused meeting until Start touch.
     */
    fun codeForTouch(): ByteArray? = try {
        if (meetingUnderWay() || state.value.paused) null else messenger.touchOffer()
    } catch (e: Exception) {
        null
    }

    /** A touch gave the other phone's bytes: the core runs the handshake. */
    fun touched(theirs: ByteArray) {
        if (meetingUnderWay() || state.value.busy || state.value.paused) return
        state.update { it.copy(status = "Touched: checking…", problem = null) }
        viewModelScope.launch {
            val shown = try {
                messenger.touched(theirs)
            } catch (e: Exception) {
                debug?.note(DebugEvent.TOUCH_FAILED, detail = (e as? FirlProblem)?.kind, error = e)
                // A fresh attempt: Bluetooth swaps once per attempt (ADR 0068 point 12).
                if (state.value.meeting == null) state.update { it.copy(status = null, problem = e.forPeople(), touchAttempt = it.touchAttempt + 1) }
                return@launch
            }
            // Null: the other phone runs the handshake; MeetingChanged follows.
            if (shown != null) show(shown)
        }
    }

    private suspend fun refreshMeeting() = show(withContext(io) { messenger.meeting() })

    /** Shows the meeting by touch as the core has it. */
    private fun show(m: Meeting?) {
        if (m == null || m.id == dismissed) return
        when (m.state) {
            MeetingState.COMPARING -> {
                touchedBy = m.person
                state.update {
                    it.copy(
                        meeting = m,
                        confirm = m.person,
                        waitingFor = null,
                        met = null,
                        status = null,
                        problem = null,
                        secondsLeft = null,
                    )
                }
            }
            MeetingState.WAITING_FOR_THEM -> state.update {
                // After a network error the core waits too, but nothing reached them: send again.
                if (confirmFailed) it.copy(meeting = m, confirm = m.person, waitingFor = null)
                else it.copy(meeting = m, confirm = null, waitingFor = m.person)
            }
            MeetingState.MET -> {
                touchedBy = m.person
                state.update { it.copy(meeting = m) }
                met(m.person)
            }
            MeetingState.CANCELLED, MeetingState.EXPIRED -> {
                if (state.value.meeting?.id != m.id) return
                dismissed = m.id
                val why = if (m.state == MeetingState.CANCELLED) {
                    "${m.person.name} said it isn't you, or the emoji differed. Nothing was kept."
                } else {
                    "Time ran out: touch again"
                }
                // A fresh attempt, so the phones can touch again (Bluetooth swaps once per
                // attempt): at once if time ran out, after Start touch if it was refused.
                state.update { it.copy(meeting = null, confirm = null, waitingFor = null, status = null, problem = why, touchAttempt = it.touchAttempt + 1, paused = m.state == MeetingState.CANCELLED) }
            }
        }
    }

    /**
     * 🔒 No other touch while a meeting is compared or waits for the other
     * phone's Confirm: phones held together over Bluetooth would otherwise
     * start a second meeting under the first.
     */
    private fun meetingUnderWay() = state.value.meeting?.state.let { it == MeetingState.COMPARING || it == MeetingState.WAITING_FOR_THEM }

    private fun underWay() = state.value.run {
        busy || secondsLeft != null || meeting?.state.let { it == MeetingState.COMPARING || it == MeetingState.WAITING_FOR_THEM }
    }

    /**
     * The person tapped Start touch: the phone listens again from scratch. Each
     * touch gets a fresh payload by itself. A finished meeting by touch is
     * cleared off the screen.
     */
    fun startTouch() {
        val done = state.value.meeting?.state == MeetingState.MET
        state.update {
            it.copy(
                touchAttempt = it.touchAttempt + 1,
                paused = false,
                status = "Ready: hold the phones back to back now",
                problem = null,
                meeting = if (done) null else it.meeting,
                met = if (done) null else it.met,
            )
        }
    }

    /** A touch gave nothing. */
    fun touchFailed(why: TouchProblem) {
        if (underWay() || state.value.paused) return // they already met by this touch, or by code
        val text = when (why) {
            TouchProblem.BROKEN -> "Too quick: touch again and hold still"
            TouchProblem.NOT_READY -> "Open “Meet someone” on the other phone too"
            TouchProblem.TOO_FAR -> "Hold the phones closer together, back to back"
            TouchProblem.CROWDED -> "More than one phone is close: move the others away and touch again"
        }
        state.update { it.copy(status = null, problem = text) }
    }

    /** The emoji match and it's them: confirms. The meeting is done when both did. */
    fun confirm() {
        val m = state.value.meeting ?: return
        val again = confirmFailed && m.state == MeetingState.WAITING_FOR_THEM
        if (state.value.busy || (m.state != MeetingState.COMPARING && !again)) return
        confirmFailed = false
        state.update { it.copy(busy = true, confirm = null, waitingFor = m.person, problem = null) }
        viewModelScope.launch {
            try {
                val person = messenger.confirmMeeting()
                state.update { it.copy(busy = false) }
                if (person != null) {
                    state.update { it.copy(meeting = m.copy(state = MeetingState.MET)) }
                    met(person)
                } else {
                    refreshMeeting()
                }
            } catch (e: Exception) {
                // Still on the screen: tapping Confirm again sends it again.
                confirmFailed = true
                state.update { it.copy(busy = false, confirm = m.person, waitingFor = null, problem = e.forPeople()) }
            }
        }
    }

    /**
     * The screen is gone. A meeting whose emoji were shown but not confirmed
     * here (or whose confirm didn't get through) is cancelled, so the other
     * phone doesn't wait for the time limit (K91). One confirmed here stays:
     * the other's confirm still completes it.
     */
    override fun onCleared() {
        val m = state.value.meeting ?: return
        val unconfirmed = m.state == MeetingState.COMPARING || confirmFailed
        if (unconfirmed && m.state != MeetingState.MET && m.id != dismissed) {
            outlive.launch { messenger.cancelMeeting() }
        }
    }

    /** It isn't them, or the emoji differ: the other phone is told, and nothing is kept. */
    fun notThem() {
        val m = state.value.meeting
        dismissed = m?.id
        touchedBy = null
        state.update {
            it.copy(meeting = null, confirm = null, waitingFor = null, status = null, secondsLeft = null, touchAttempt = it.touchAttempt + 1, paused = true)
        }
        if (m != null) viewModelScope.launch { messenger.cancelMeeting() }
    }

    /** The paste field changed. */
    fun theirCodeChanged(code: String) = state.update { it.copy(theirCode = code, problem = null) }

    /** A code was scanned (null: the person went back). */
    fun scanned(code: String?) {
        if (code == null) return
        theirCodeChanged(code)
        take()
    }

    /** Takes the code in the field. */
    fun take() {
        val code = state.value.theirCode.trim()
        if (code.isEmpty()) return
        if (!state.value.busy) touchedBy = null
        take(code, waitFor = null)
    }

    /** Takes a scanned or pasted code (dev); [waitFor] is always null now. */
    private fun take(code: String, waitFor: Person?) {
        val byCode = byCode ?: return
        if (state.value.busy) return
        state.update {
            it.copy(
                busy = true,
                confirm = null,
                waitingFor = waitFor,
                met = null,
                problem = null,
                status = null,
                secondsLeft = null,
            )
        }
        theyFinishedIt = false
        viewModelScope.launch {
            try {
                val person = byCode.meet(code)
                state.update { it.copy(busy = false, theirCode = "") }
                when {
                    theyFinishedIt -> {} // both took at once: already told
                    person != null -> {
                        met(person)
                        newCode()
                    }
                    else -> state.update {
                        val status = "Now let them take your code".takeIf { waitFor == null }
                        it.copy(status = status, secondsLeft = secondsLeft())
                    }
                }
            } catch (e: Exception) {
                state.update { it.copy(busy = false, waitingFor = null, problem = e.forPeople()) }
            }
        }
    }

    companion object {
        /** How often a new code is shown: well before the old one expires, at 2 minutes. */
        const val CODE_REFRESH_MS = 90_000L

        /** How long a code stays when the other person still has to take it. */
        const val CODE_KEPT_MS = 110_000L

        /** Not every second: screen readers would announce each change. */
        const val TICK_MS = 10_000L
    }
}

/** Who was met, if this is the end of a meeting. */
private fun Change.metPerson(): Person? = when (this) {
    is Change.ContactAdded -> contact
    is Change.MetAgain -> contact
    else -> null
}
