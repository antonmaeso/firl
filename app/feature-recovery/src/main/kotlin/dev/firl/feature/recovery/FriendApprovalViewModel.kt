package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.ShareKind
import dev.firl.domain.ShareRequest
import dev.firl.domain.WordsRecovery
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What a friend's phone says when it is too old to keep a piece (ADR 0069). */
const val TOO_OLD_FOR_FRIEND = "This phone is too old to keep a recovery piece for a friend. Choose another friend."

/** One request on a friend's phone, and where it stands. */
data class FriendRequestState(val request: ShareRequest, val waiting: Boolean = false, val outcome: String? = null)

/** What a friend's phone shows: requests waiting for this phone's unlock. Nothing here lists the other friends. */
data class FriendApprovalState(
    val requests: List<FriendRequestState> = emptyList(),
    val problem: String? = null,
    /** This phone is Android 9 or 10: it can't keep a piece for a friend (ADR 0069). */
    val tooOld: Boolean = false,
)

/**
 * A friend's approval (ADR 0069): the person asks for help, the phone's unlock runs, and
 * the answer goes back to the asker. The core answers no request on its own; nothing here
 * blocks on the person. A request the person declines is dropped.
 */
class FriendApprovalViewModel(
    private val recovery: WordsRecovery,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(FriendApprovalState())

    /** Requests the person said "Not now" to. The core keeps them until they expire, so they're hidden here. */
    private val dismissed = mutableSetOf<String>()

    /** The screen's state. */
    val ui: StateFlow<FriendApprovalState> = state.asStateFlow()

    init {
        refresh()
        viewModelScope.launch {
            recovery.changes.collect { refresh() }
        }
    }

    /** Reads the waiting requests again. Keeps what the screen already knows about each one. */
    fun refresh() {
        viewModelScope.launch {
            try {
                val requests = withContext(io) { recovery.shareRequests() }.filterNot { it.id in dismissed }
                val canKeep = withContext(io) { recovery.friendCanKeepPiece() }
                state.update { old ->
                    old.copy(
                        tooOld = !canKeep,
                        requests = requests.map { r ->
                            val before = old.requests.firstOrNull { it.request.id == r.id }
                            before?.copy(request = r) ?: FriendRequestState(r)
                        },
                        problem = null,
                    )
                }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }

    /** The person asked for help: the phone's unlock starts. */
    fun help(id: String) = act(id) {
        if (state.value.tooOld) {
            mark(id) { it.copy(outcome = TOO_OLD_FOR_FRIEND) }
            return@act
        }
        recovery.answerShareRequest(id)
        mark(id) { it.copy(waiting = true, outcome = null) }
    }

    /** The person declined: the request is dropped without an answer. */
    fun decline(id: String) = act(id) {
        dismissed += id
        recovery.declineShareRequest(id)
        state.update { s -> s.copy(requests = s.requests.filterNot { it.request.id == id }) }
    }

    /** Shown once the unlock has finished (called by the app when the answer is known). */
    fun showOutcome(id: String, text: String) = mark(id) { it.copy(waiting = false, outcome = text) }

    /** The text for a request's kind, as a friend sees it. */
    fun describe(r: ShareRequest): String = when (r.kind) {
        ShareKind.ENROL -> "${r.askerName} is adding this phone as a friend"
        ShareKind.RECOVER -> "${r.askerName} is recovering an account with the words"
    }

    private fun mark(id: String, change: (FriendRequestState) -> FriendRequestState) =
        state.update { s -> s.copy(requests = s.requests.map { if (it.request.id == id) change(it) else it }) }

    private fun act(id: String, block: suspend () -> Unit) {
        viewModelScope.launch {
            try {
                withContext(io) { block() }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
        }
    }
}
