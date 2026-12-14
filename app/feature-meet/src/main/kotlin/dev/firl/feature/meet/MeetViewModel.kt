package dev.firl.feature.meet

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Change
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.domain.forPeople
import dev.firl.platform.TouchProblem
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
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
    /** Touched this person: is it them? Nothing is taken until [MeetViewModel.confirm]. */
    val confirm: Person? = null,
    /** Confirmed this person, who may still have to confirm us. */
    val waitingFor: Person? = null,
    /** Met this person by touch, just now. */
    val met: Person? = null,
    /** What the other phone calls this one's owner, to compare. */
    val myName: String = "",
    /** Got theirs, and the meeting isn't done: about how long there still is. */
    val secondsLeft: Int? = null,
    val problem: String? = null,
    /** Goes up each time the person taps Start touch: NFC listens again from scratch. */
    val touchAttempt: Int = 0,
) {
    val step: MeetStep
        get() = when {
            confirm != null -> MeetStep.CONFIRM
            waitingFor != null || met != null -> MeetStep.FINISH
            else -> MeetStep.TOUCH
        }
}

/**
 * Meeting in person (dev build: codes swapped by touch, ADR 0037, or shown
 * as QR or pasted, ADR 0033).
 * Both phones take each other's code; whoever is second completes it, and
 * both then hear about the new contact.
 *
 * The core holds one meeting at a time: a new code cancels a half-finished
 * one. So once this phone took theirs, its own code stays until it expires.
 */
class MeetViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(MeetState())

    /** The screen's state. */
    val ui: StateFlow<MeetState> = state.asStateFlow()

    /** How long ago the code on the screen was made. */
    @Volatile private var codeAge = 0L

    /** One new code at a time: a touch asks for one on its own thread. */
    private val making = Any()

    /** The code the last touch gave, and whose it is. */
    private var touchedCode: String? = null
    private var touchedBy: Person? = null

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
        withContext(io) {
            synchronized(making) {
                // A touch may have made one, and given it away, just now.
                if (!onlyIfOld || codeAge >= CODE_REFRESH_MS) makeCode()
            }
        }
    }

    private fun makeCode(): String? = try {
        messenger.meetCode().also { code ->
            codeAge = 0
            state.update { it.copy(myCode = code) }
        }
    } catch (e: Exception) {
        state.update { it.copy(problem = e.forPeople()) }
        null
    }

    /**
     * What a phone touching this one gets, on any thread: a fresh code, so
     * both people have the full time to confirm. Once a meeting is under way
     * it stays the same, as a new one would cancel it.
     */
    fun codeForTouch(): ByteArray? = synchronized(making) {
        val now = state.value
        val code = if (now.busy || now.secondsLeft != null) now.myCode else makeCode()
        code?.hexToByteArray()
    }

    /** A touch gave this code: asks whether it's the right person. */
    fun touched(theirs: ByteArray) {
        val code = theirs.toHexString()
        viewModelScope.launch {
            val person = try {
                withContext(io) { messenger.whoseCode(code) }
            } catch (e: Exception) {
                if (!underWay()) state.update { it.copy(problem = e.forPeople()) }
                return@launch
            }
            val known = touchedBy.takeIf { underWay() }
            when {
                state.value.busy -> {}
                // Someone else, while this one is being asked about or waited
                // for: the name must not change under the person's finger.
                known != null && known.id != person.id -> {}
                known != null && touchedCode == code -> {} // touched twice
                else -> {
                    touchedCode = code
                    touchedBy = person
                    state.update {
                        it.copy(
                            confirm = person,
                            waitingFor = null,
                            met = null,
                            status = null,
                            problem = null,
                            secondsLeft = secondsLeft(),
                        )
                    }
                }
            }
        }
    }

    private fun underWay() = state.value.run { busy || secondsLeft != null }

    /**
     * The person tapped Start touch: NFC listens again from scratch, and a
     * fresh code gives both people the full time. While a meeting is under
     * way the code stays, as a new one would cancel it.
     */
    fun startTouch() {
        val fresh = !underWay()
        state.update {
            it.copy(
                touchAttempt = it.touchAttempt + 1,
                status = "Ready: hold the phones back to back now",
                problem = null,
            )
        }
        if (fresh) viewModelScope.launch { newCode() }
    }

    /** A touch gave nothing. */
    fun touchFailed(why: TouchProblem) {
        if (underWay()) return // they already have each other's code
        val text = when (why) {
            TouchProblem.BROKEN -> "Too quick: touch again and hold still"
            TouchProblem.NOT_READY -> "Open “Meet someone” on the other phone too"
        }
        state.update { it.copy(status = null, problem = text) }
    }

    /** It's them: takes their code. The meeting is done when both did. */
    fun confirm() {
        val person = state.value.confirm ?: return
        val code = touchedCode ?: return
        take(code, waitFor = person)
    }

    /** It isn't them. A new code makes the one they were given useless. */
    fun notThem() {
        touchedCode = null
        touchedBy = null
        state.update { it.copy(confirm = null, status = null, secondsLeft = null) }
        viewModelScope.launch { newCode() }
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

    /** [waitFor]: who was touched; null when the code was scanned or pasted. */
    private fun take(code: String, waitFor: Person?) {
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
                val person = messenger.meet(code)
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
