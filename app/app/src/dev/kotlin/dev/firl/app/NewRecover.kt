package dev.firl.app

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.WordsRecovery
import dev.firl.feature.recovery.NewPhoneViewModel
import dev.firl.feature.recovery.RecoveryMeetingsScreen
import dev.firl.feature.recovery.RecoveryProblemsScreen
import dev.firl.feature.recovery.RecoveryStartScreen
import dev.firl.feature.recovery.RecoveryWordsScreen
import kotlinx.coroutines.Dispatchers

/**
 * Dev build: the new phone's recovery. Start, the six words, then one meeting per friend.
 * Each meeting that confirms runs the friend's hold and then ask (both in that one meeting).
 * The app doesn't end the meeting here: the core doesn't export words_meeting_end yet.
 */
@Composable
fun NewRecover(recovery: WordsRecovery?, onBack: () -> Unit, onMeet: () -> Unit) {
    if (recovery == null) {
        Column(Modifier.fillMaxSize().padding(24.dp)) {
            Text("Open the phone first.", color = MaterialTheme.colorScheme.onBackground)
            WideOutlinedButton("Back", onClick = onBack, modifier = Modifier.fillMaxWidth())
        }
        return
    }
    val vm = remember(recovery) { NewRecoverSession.model(recovery) }
    val ui by vm.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
            when {
                !ui.inRecovery -> RecoveryStartScreen(
                    onRecover = { vm.startRecovery() },
                    onNew = onBack,
                )
                !ui.wordsEntered -> RecoveryWordsScreen(
                    typed = ui.typed,
                    note = ui.note,
                    onType = { i, w -> vm.typeWord(i, w) },
                    onNext = { vm.enterWords() },
                )
                else -> RecoveryMeetingsScreen(
                    meetings = ui.meetings,
                    resumed = ui.meetings.friendsMet > 0,
                    busy = ui.busy,
                    onMeet = {
                        // The friend's hold and ask run in the next meeting that confirms.
                        MeetingHandoff.expectFriend { vm.meetFriend() }
                        onMeet()
                    },
                )
            }
        }
        ui.problem?.let { p -> RecoveryProblemsScreen(p, onTryAgain = { vm.dismissProblem() }, onStartNew = onBack) }
    }
}

private object NewRecoverSession {
    private var recoveryNow: WordsRecovery? = null
    private var model: NewPhoneViewModel? = null

    fun model(recovery: WordsRecovery): NewPhoneViewModel {
        if (recoveryNow !== recovery || model == null) {
            recoveryNow = recovery
            model = NewPhoneViewModel(recovery)
        }
        return model!!
    }
}
