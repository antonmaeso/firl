package dev.firl.feature.recovery

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import dev.firl.domain.LostPhone
import dev.firl.domain.Messenger
import dev.firl.domain.forPeople
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the lost phone screen shows. */
data class LostPhoneState(
    /** The recovery under way; null until a friend of the lost phone met this one. */
    val lost: LostPhone? = null,
    /** Ids ticked to vouch, before they're chosen. */
    val ticked: Set<String> = emptySet(),
    val busy: Boolean = false,
    val problem: String? = null,
) {
    /** The vouchers are chosen: the screen shows who vouched. */
    val chosen: Boolean get() = lost?.vouchers?.isNotEmpty() == true

    /** Can the ticked friends be chosen? */
    val canChoose: Boolean get() = lost != null && ticked.size >= lost.needed && !busy
}

/**
 * Three Amigos recovery on a new phone (ADR 0063): meet a recovery friend of
 * the lost phone, who says whose it is; choose which friends will vouch;
 * meet each; once all vouched, contacts follow in 48 hours. Read again on
 * every change, and every few seconds while the screen runs [watch]
 * (friends answer in the background).
 */
class LostPhoneViewModel(
    private val messenger: Messenger,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val everyMillis: Long = 3_000,
) : ViewModel() {
    private val state = MutableStateFlow(LostPhoneState())

    /** The screen's state. */
    val ui: StateFlow<LostPhoneState> = state.asStateFlow()

    init {
        viewModelScope.launch {
            reload()
            messenger.changes.collect { reload() }
        }
    }

    /** Reads again every few seconds until the caller (the shown screen) stops. */
    suspend fun watch() {
        while (true) {
            delay(everyMillis)
            reload()
        }
    }

    private suspend fun reload() {
        try {
            val lost = withContext(io) { messenger.lostPhone() }
            state.update { s ->
                // Ticks start as the friends met so far, until chosen.
                val ticked = if (s.ticked.isEmpty() && lost != null && lost.vouchers.isEmpty()) {
                    val met = withContext(io) { messenger.contacts().map { it.id }.toSet() }
                    lost.friends.map { it.id }.filter { it in met }.toSet()
                } else {
                    s.ticked
                }
                s.copy(lost = lost, ticked = ticked)
            }
        } catch (e: Exception) {
            state.update { it.copy(problem = e.forPeople()) }
        }
    }

    /** Ticks or unticks a friend. */
    fun toggle(id: String) = state.update {
        it.copy(ticked = if (id in it.ticked) it.ticked - id else it.ticked + id, problem = null)
    }

    /** These friends will vouch: those met are asked at once. */
    fun choose() {
        val s = state.value
        if (!s.canChoose) return
        busy { messenger.chooseVouchers(s.ticked.toList()) }
    }

    /** Asks the vouchers met so far again (after meeting one). */
    fun ask() = busy { messenger.askVouches() }

    private fun busy(step: suspend () -> Unit) {
        state.update { it.copy(busy = true, problem = null) }
        viewModelScope.launch {
            try {
                withContext(io) { step() }
            } catch (e: Exception) {
                state.update { it.copy(problem = e.forPeople()) }
            }
            reload()
            state.update { it.copy(busy = false) }
        }
    }
}
