package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.Messenger
import dev.firl.domain.RecoveryState
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * What the recover screen shows. [words] and [typing] are a secret:
 * [toString] leaves them out.
 */
data class RecoverState(
    /** The words typed so far, each a known recovery word. */
    val words: List<String> = emptyList(),
    /** What is in the field now. */
    val typing: String = "",
    /** Which word (from 0) the field replaces; null: it adds the next one. */
    val editing: Int? = null,
    /** With 24 words: do they add up (checksum)? Null with fewer. */
    val addsUp: Boolean? = null,
    /** Read from the core: can this phone recover? */
    val checked: Boolean = false,
    val allowed: Boolean = true,
    /** A recovery the app forgot the words of: they're typed again. */
    val resuming: Boolean = false,
    /** The core is starting the recovery. */
    val recovering: Boolean = false,
    /** Started: friends' phones are finding this one. */
    val started: Boolean = false,
    val problem: String? = null,
) {
    /** The number (from 1) of the word the field is for. */
    val wordNumber: Int get() = (editing ?: words.size) + 1

    /**
     * Is the field shown? Not once all 24 are typed (unless one is being
     * changed): then the screen also closes the keyboard, which would
     * otherwise stay up over Undo and Start, and whose Back would leave.
     */
    val asksForWord: Boolean get() = words.size < WordsViewModel.WORDS || editing != null

    /** Can the recovery start? */
    val canRecover: Boolean get() = allowed && addsUp == true && !recovering && !started

    override fun toString() =
        "RecoverState(${words.size} words, editing=$editing, addsUp=$addsUp, allowed=$allowed, resuming=$resuming, " +
            "recovering=$recovering, started=$started)"
}

/**
 * Recovers an old identity on this new phone (roadmap 3.2, screen 9): the
 * 24 words are typed one by one, each checked as it's finished (space or
 * Next); all 24 are checked together (they must add up) before the core
 * starts. Pasting or typing them all at once works too. QR scanning comes
 * later (K144).
 */
class RecoverViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(RecoverState())

    /** The screen's state. */
    val ui: StateFlow<RecoverState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            try {
                val status = withContext(io) { messenger.recovery() }
                val again = (status.state as? RecoveryState.Recovering)?.needsWords == true
                state.update { it.copy(checked = true, allowed = status.canRecover || again, resuming = again) }
            } catch (e: Exception) {
                state.update { it.copy(checked = true, problem = e.forPeople()) }
            }
        }
    }

    /**
     * What the field held when words were last taken out of it. Until the
     * field shows what is left, fast typing (or a script) builds on that old
     * text; it isn't counted twice.
     */
    private var stale: String? = null

    /**
     * The field changed. Every word finished with a space (or a line) is
     * checked: a recovery word is added (or replaces the one being edited),
     * anything else stays in the field with a problem.
     */
    fun typed(raw: String) {
        val base = stale
        val skip = when {
            base == null -> 0
            raw == base -> return
            raw.startsWith(base) -> base.length
            else -> 0.also { stale = null }
        }
        val used = take(raw.substring(skip))
        if (used > 0) stale = raw.substring(0, skip + used)
    }

    /** Takes the finished words at the start of [text]; returns how many of its characters they used. */
    private fun take(text: String): Int {
        var used = 0
        state.update { s ->
            val words = s.words.toMutableList()
            var editing = s.editing
            var problem: String? = null
            var at = 0
            while (true) {
                val m = FINISHED.find(text, at)?.takeIf { it.range.first == at } ?: break
                val word = m.groupValues[1].lowercase()
                if (!known(word)) {
                    problem = "Word ${(editing ?: words.size) + 1} isn't a recovery word: check its spelling"
                    break
                }
                val i = editing
                if (i != null) {
                    words[i] = word
                    editing = null
                } else if (words.size < WordsViewModel.WORDS) {
                    words += word
                }
                at = m.range.last + 1
            }
            used = at
            s.copy(words = words, editing = editing, typing = text.substring(at).trim(), addsUp = addsUp(words), problem = problem)
        }
        return used
    }

    /** Next on the keyboard: the word in the field is finished. */
    fun finishWord() {
        stale = null
        take(state.value.typing + " ")
    }

    /** Changes word [index] (from 0): it goes into the field. */
    fun edit(index: Int) = state.update {
        stale = null
        if (index !in it.words.indices || it.started) it else it.copy(editing = index, typing = it.words[index], problem = null)
    }

    /** Takes back the last word, or stops editing one. */
    fun undo() = state.update {
        stale = null
        when {
            it.editing != null -> it.copy(editing = null, typing = "", problem = null)
            it.words.isNotEmpty() -> it.words.dropLast(1).let { w -> it.copy(words = w, addsUp = addsUp(w), problem = null) }
            else -> it
        }
    }

    /** Starts the recovery with the 24 words. */
    fun recover() {
        val s = state.value
        if (!s.canRecover) return
        state.update { it.copy(recovering = true, problem = null) }
        viewModelScope.launch {
            try {
                withContext(io) { messenger.recover(s.words.joinToString(" ")) }
                // Started: the words aren't needed here any more.
                state.update { RecoverState(checked = true, allowed = it.allowed, resuming = it.resuming, started = true) }
            } catch (e: Exception) {
                state.update { it.copy(recovering = false, problem = e.forPeople()) }
            }
        }
    }

    override fun onCleared() {
        state.value = RecoverState(started = state.value.started)
    }

    private fun known(word: String) = messenger.checkRecoveryWords(word).unknown.isEmpty()

    private fun addsUp(words: List<String>): Boolean? =
        if (words.size < WordsViewModel.WORDS) null else messenger.checkRecoveryWords(words.joinToString(" ")).valid

    private companion object {
        /** A finished word: maybe spaces, the word, then a space or line. */
        val FINISHED = Regex("\\s*(\\S+)\\s+")
    }
}
