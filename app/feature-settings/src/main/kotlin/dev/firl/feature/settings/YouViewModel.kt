package dev.firl.feature.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.DebugEvent
import dev.firl.domain.DebugLog
import dev.firl.domain.MailReport
import dev.firl.domain.MailSettings
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneSession
import dev.firl.domain.RecoveryStatus
import dev.firl.domain.forPeople
import dev.firl.domain.relayProblem
import dev.firl.platform.Appearance
import dev.firl.platform.Settings
import dev.firl.platform.TextSharer
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the You screen shows. */
data class YouState(
    /** What others call this phone's owner, until people have names. */
    val name: String = "",
    val met: Int = 0,
    /** The relay in use. */
    val relay: String? = null,
    /** Is [relay] the build's own (dev: a public test relay)? */
    val relayIsDefault: Boolean = false,
    /** The relay field while it's being changed. */
    val editing: String? = null,
    val relayProblem: String? = null,
    /** Light, dark, or as the phone is set. */
    val appearance: Appearance = Appearance.SYSTEM,
    /** The name given at the welcome; sent to each person met (ADR 0065). Null if none. */
    val ownName: String? = null,
    /** The owner's photo (a small JPEG), sent with the name; null if none. */
    val ownPhoto: ByteArray? = null,
    /** A chosen photo couldn't be read. */
    val photoProblem: Boolean = false,
    /** Recovery on this phone; null until read. */
    val recovery: RecoveryStatus? = null,
    /** The name field while it's being changed. */
    val editingName: String? = null,
    val problem: String? = null,
    /** Where this phone's key lives and whether its attestation passes (ADR 0060). */
    val key: String? = null,
    /** The recovery friends chosen (Three Amigos, ADR 0063). */
    val friends: List<String> = emptyList(),
    /** A Three Amigos recovery is under way on this phone. */
    val lostPhone: Boolean = false,
    /** A move this phone didn't ask for, waiting for the owner (K153), or null. */
    val move: MoveAsk? = null,
    /** Dev builds: how many hours the clock was moved on; null in release builds. */
    val clockAheadHours: Int? = null,
    /** Dev builds: how many friends must vouch (ADR 0066); null in release builds. */
    val vouchesNeeded: Int? = null,
    /** What this phone holds for friends (ADR 0043); null until read. */
    val mail: MailSettings? = null,
    /** Whose mail this phone holds. */
    val holdsFor: List<String> = emptyList(),
    /** Who asks to have their mail held. */
    val mailAsks: List<String> = emptyList(),
    /** Asking "really?" before turning it off, as friends lose their mailbox. */
    val turningMailOff: Boolean = false,
    /** Dev builds: is there a mailbox monitor? */
    val hasMailMonitor: Boolean = false,
    /** Dev builds: the mailbox monitor while it's open. */
    val mailReport: MailReport? = null,
)

/** A move from this phone's key that its friends signed (K153): who signed it. */
data class MoveAsk(val friends: List<String>)

/**
 * About this phone's owner, their recovery (roadmap 3.2, screen 8) and the
 * settings; read again whenever anything changes.
 */
class YouViewModel(
    private val messenger: Messenger,
    private val session: PhoneSession,
    private val settings: Settings,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val debugLog: DebugLog? = null,
    private val sharer: TextSharer? = null,
) : ViewModel() {
    private val state = MutableStateFlow(YouState(appearance = settings.appearance))

    /** The screen's state. */
    val ui: StateFlow<YouState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            reload()
            messenger.changes.collect { reload() }
        }
    }

    /** Reads everything again (also when the screen comes back). */
    fun refresh() {
        viewModelScope.launch { reload() }
    }

    private suspend fun reload() {
        state.value = try {
            val (name, met, chosen) = withContext(io) {
                Triple(messenger.me().firstName, messenger.contacts().size, settings.relayUrl?.ifEmpty { null })
            }
            val recovery = withContext(io) { messenger.recovery() }
            val friends = withContext(io) { messenger.recoveryFriends().map { it.name } }
            val lostPhone = withContext(io) { messenger.lostPhone() != null }
            val holdsFor = withContext(io) { messenger.contacts().filter { messenger.mailWith(it.id).iHold } }
            val mail = withContext(io) { messenger.mailSettings() }
            val asks = withContext(io) { messenger.mailRequests() }
            val report = if (state.value.mailReport == null) null else withContext(io) { messenger.devMail?.report() }
            val move = withContext(io) { messenger.pendingMove()?.let { MoveAsk(it.friends.map { f -> f.name }) } }
            state.value.copy(
                mail = mail,
                holdsFor = holdsFor.map { it.name },
                mailAsks = asks.map { it.name },
                hasMailMonitor = messenger.devMail != null,
                // Not opened again if it was closed meanwhile.
                mailReport = state.value.mailReport?.let { report },
                key = messenger.keyProtection().forPeople(),
                name = name,
                met = met,
                relay = chosen ?: session.defaultRelay,
                relayIsDefault = chosen == null,
                ownName = settings.ownName,
                ownPhoto = settings.ownPhoto,
                recovery = recovery,
                friends = friends,
                lostPhone = lostPhone,
                move = move,
                clockAheadHours = messenger.devClock?.aheadHours(),
                vouchesNeeded = messenger.devClock?.vouchesNeeded(),
                problem = null,
            )
        } catch (e: Exception) {
            state.value.copy(problem = e.forPeople())
        }
    }

    /** K153: the owner says the move is theirs; nothing is cancelled. */
    fun keepMove() {
        viewModelScope.launch {
            try {
                withContext(io) { messenger.keepMove() }
                state.update { it.copy(move = null, problem = null) }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** K153: the owner cancels the move: the cancel goes to the groups and the friends' cards. */
    fun cancelMove() {
        viewModelScope.launch {
            try {
                withContext(io) { messenger.cancelMove() }
                state.update { it.copy(move = null, problem = null) }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /**
     * Dev builds: moves the clock on a day (ADR 0063 part 8). Every phone in
     * a test must be moved on together.
     */
    fun moveClockOn() {
        val clock = messenger.devClock ?: return
        clock.moveOn(HOURS_A_DAY)
        state.update { it.copy(clockAheadHours = clock.aheadHours()) }
    }

    /**
     * Dev builds: how many friends must vouch, 3 → 2 → 1 → 3 (ADR 0066).
     * Every phone in a test must use the same number.
     */
    fun nextVouchesNeeded() {
        val clock = messenger.devClock ?: return
        val now = clock.vouchesNeeded()
        clock.setVouchesNeeded(if (now <= 1) 3 else now - 1)
        state.update { it.copy(vouchesNeeded = clock.vouchesNeeded()) }
    }

    /**
     * Holds friends' mail or not (ADR 0043). Turning it off while this phone
     * holds someone's asks first: they are told and must ask again.
     */
    fun holdMail(on: Boolean) {
        if (!on && state.value.holdsFor.isNotEmpty()) {
            state.update { it.copy(turningMailOff = true) }
        } else {
            changeMail { it.copy(on = on) }
        }
    }

    /** Turns it off, once [holdMail] asked. */
    fun turnMailOff() {
        if (!state.value.turningMailOff) return
        keepMailOn()
        changeMail { it.copy(on = false) }
    }

    /** Leaves it on. */
    fun keepMailOn() = state.update { it.copy(turningMailOff = false) }

    /** Holds at most [mb] MB for all friends together. */
    fun chooseMailTotal(mb: Int) = changeMail { it.copy(totalMb = mb) }

    /** Holds messages of at most [kb] KB. */
    fun chooseLargestMail(kb: Int) = changeMail { it.copy(largestKb = kb) }

    private fun changeMail(change: (MailSettings) -> MailSettings) {
        val now = state.value.mail ?: return
        viewModelScope.launch {
            try {
                withContext(io) { messenger.setMailSettings(change(now)) }
                reload()
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** Dev builds: opens the mailbox monitor, or reads it again. */
    fun readMailMonitor() {
        val monitor = messenger.devMail ?: return
        viewModelScope.launch {
            val report = withContext(io) { monitor.report() }
            state.update { it.copy(mailReport = report) }
        }
    }

    /** Dev builds: closes the mailbox monitor. */
    fun closeMailMonitor() = state.update { it.copy(mailReport = null) }

    /** Keeps [choice] as how the app looks; the theme follows at once. */
    fun chooseAppearance(choice: Appearance) {
        settings.appearance = choice
        state.update { it.copy(appearance = choice) }
    }

    /** Opens the name field. */
    fun editName() = state.update { it.copy(editingName = it.ownName.orEmpty()) }

    /** The name field changed. */
    fun nameChanged(text: String) = state.update { it.copy(editingName = text.take(MAX_NAME)) }

    /** Keeps the typed name (blank: none): meetings from now on send it. */
    fun saveName() {
        val name = state.value.editingName?.trim()?.ifEmpty { null }
        settings.ownName = name
        session.profileChanged()
        state.update { it.copy(ownName = name, editingName = null) }
    }

    /** A photo was chosen (already made small): meetings from now on send it. */
    fun photoPicked(jpeg: ByteArray) {
        settings.ownPhoto = jpeg
        session.profileChanged()
        state.update { it.copy(ownPhoto = jpeg, photoProblem = false) }
    }

    /** The chosen photo couldn't be read. */
    fun photoFailed() = state.update { it.copy(photoProblem = true) }

    /** No photo: meetings from now on send none. */
    fun removePhoto() {
        settings.ownPhoto = null
        session.profileChanged()
        state.update { it.copy(ownPhoto = null, photoProblem = false) }
    }

    /** Leaves the name as it is. */
    fun keepName() = state.update { it.copy(editingName = null) }

    /** Opens the relay field: empty means the build's own. */
    fun editRelay() = state.update { it.copy(editing = if (it.relayIsDefault) "" else it.relay.orEmpty(), relayProblem = null) }

    /** The relay field changed. */
    fun relayChanged(text: String) = state.update { it.copy(editing = text, relayProblem = null) }

    /** Leaves the relay as it is. */
    fun keepRelay() = state.update { it.copy(editing = null, relayProblem = null) }

    /** Keeps the typed relay. True if the app must now start again to use it. */
    fun saveRelay(): Boolean {
        val chosen = state.value.editing?.trim()?.ifEmpty { null }
        chosen?.let(::relayProblem)?.let { problem ->
            state.update { it.copy(relayProblem = problem) }
            return false
        }
        val before = state.value.relay
        settings.relayUrl = chosen.takeIf { it != session.defaultRelay }
        keepRelay()
        val changed = (chosen ?: session.defaultRelay) != before
        if (changed) debugLog?.note(DebugEvent.RELAY_CHANGED)
        return changed
    }

    /** Can the debug log be shared from here? */
    val canShareDebugLog: Boolean get() = debugLog != null && sharer != null

    /** Offers the debug log (ADR 0081: no messages, names or contacts) to the app the person picks. */
    fun shareDebugLog() {
        val log = debugLog ?: return
        sharer?.share("firl debug log", log.export())
    }

    private companion object {
        /** As long as the core keeps names (`firl_node::MAX_NAME_CHARS`). */
        const val MAX_NAME = 40

        /** What one tap on "Move the clock on" adds. */
        const val HOURS_A_DAY = 24
    }
}
