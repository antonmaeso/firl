package dev.firl.app

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.WordsPhase
import dev.firl.domain.WordsRecovery
import dev.firl.feature.recovery.FriendsEnrolmentScreen
import dev.firl.feature.recovery.SetUpWordsScreen
import dev.firl.feature.recovery.WordsEntryScreen
import dev.firl.feature.recovery.WordsRecoveryViewModel

/** The words-and-friends setup is in dev builds only until the 24-word screens are removed (ADR 0069). */
internal const val NEW_WORDS_IN_BUILD = true

/**
 * The words-and-friends setup: make the words, then add friends one at a time. A friend is met with
 * the shared meeting; the person it hands over is enrolled with the typed words (MeetingHandoff).
 * The session keeps the view model while the meeting runs, so the typed words survive it.
 */
@Composable
fun NewWordsEntry(recovery: WordsRecovery?, onBack: () -> Unit, onMeet: () -> Unit) {
    if (recovery == null) {
        Column(Modifier.fillMaxSize().padding(24.dp)) {
            Text("Open the phone first.", color = MaterialTheme.colorScheme.onBackground)
            WideOutlinedButton("Back", onClick = onBack, modifier = Modifier.fillMaxWidth())
        }
        return
    }
    val vm = remember(recovery) { NewWordsSession.setup(recovery) }
    val ui by vm.ui.collectAsState()
    var typing by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
            when {
                ui.words.isNotEmpty() -> SetUpWordsScreen(
                    ui.words,
                    confirmed = false,
                    onConfirmedChange = { if (it) vm.wordsConfirmed() },
                    onContinue = {},
                )
                ui.progress.phase == WordsPhase.NOT_SET_UP -> Column(Modifier.fillMaxSize().padding(24.dp)) {
                    WideButton("Make the words", onClick = { vm.beginSetup() }, modifier = Modifier.fillMaxWidth())
                }
                typing -> WordsEntryScreen(
                    typed = ui.typed,
                    wordCount = ui.progress.shape.wordCount,
                    unknownAt = ui.unknownAt,
                    problem = ui.entryProblem,
                    busy = ui.busy,
                    onChange = { vm.typeWords(it) },
                    onAddFriend = {
                        // Checks the words first, then waits for the meeting to hand over the friend.
                        vm.checkTypedWords {
                            MeetingHandoff.expectFriend { id ->
                                typing = false
                                vm.addFriendWithTypedWords(id)
                            }
                            onMeet()
                        }
                    },
                    onBack = { vm.clearTyped(); typing = false },
                )
                else -> FriendsEnrolmentScreen(
                    progress = ui.progress,
                    enrolled = List(ui.progress.friendsEnrolled) { "Friend ${it + 1}" },
                    onAddFriend = { typing = true },
                    onFinish = { vm.finishEnrolment() },
                )
            }
        }
        ui.problem?.let { Text(it, color = MaterialTheme.colorScheme.onBackground, modifier = Modifier.padding(horizontal = 24.dp)) }
        WideOutlinedButton(
            "Back",
            onClick = {
                MeetingHandoff.cancelExpected()
                vm.clearTyped()
                onBack()
            },
            modifier = Modifier.fillMaxWidth().padding(24.dp),
        )
    }
}

/** Keeps one setup view model for the app's life, so a meeting can leave and come back to it. */
private object NewWordsSession {
    private var recoveryNow: WordsRecovery? = null
    private var viewModel: WordsRecoveryViewModel? = null

    fun setup(recovery: WordsRecovery): WordsRecoveryViewModel {
        if (recoveryNow !== recovery || viewModel == null) {
            recoveryNow = recovery
            viewModel = WordsRecoveryViewModel(recovery)
        }
        return viewModel!!
    }
}
