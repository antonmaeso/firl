package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.ContactCard
import dev.firl.domain.WordsRecovery
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Recovery cards from contacts. "Check and wait" marks one accepted; the 48 hours run on the core. */
data class ContactCardsState(
    val cards: List<ContactCard> = emptyList(),
    val waiting: Set<String> = emptySet(),
    val reported: Set<String> = emptySet(),
)

class ContactCardViewModel(
    private val recovery: WordsRecovery,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) : ViewModel() {
    private val state = MutableStateFlow(ContactCardsState())

    /** The screen's state. */
    val ui: StateFlow<ContactCardsState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            val cards = withContext(io) { recovery.contactCards() }
            state.update { it.copy(cards = cards) }
        }
    }

    fun checkAndWait(id: String) {
        viewModelScope.launch {
            withContext(io) { recovery.acceptContactCard(id) }
            state.update { it.copy(waiting = it.waiting + id) }
        }
    }

    /** "Report a problem": kept on the card for the person to read; the move is not cancelled from here. */
    fun reportProblem(id: String) = state.update { it.copy(reported = it.reported + id) }
}
