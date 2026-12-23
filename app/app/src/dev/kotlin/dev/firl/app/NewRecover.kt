package dev.firl.app

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.Messenger
import dev.firl.domain.PendingMove
import dev.firl.domain.RecoveryProblem
import dev.firl.domain.WordsRecovery
import dev.firl.feature.recovery.NewPhoneViewModel
import dev.firl.feature.recovery.RecoveryCancelledScreen
import dev.firl.feature.recovery.RecoveryMeetingsScreen
import dev.firl.feature.recovery.RecoveryProblemsScreen
import dev.firl.feature.recovery.RecoveryStartScreen
import dev.firl.feature.recovery.RecoveryWaitScreen
import dev.firl.feature.recovery.RecoveryWordsScreen
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.koin.compose.koinInject

/**
 * Dev build: the new phone's recovery (ADR 0069). The words once, then one meeting per friend, then
 * the 48 hours. A meeting that both confirm runs the friend's hold and ask by itself
 * ([MeetingHandoff]), and the last friend's answer starts the wait.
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
    val messenger = koinInject<Messenger>()
    val fits by produceState<Boolean?>(null, recovery) { value = withContext(Dispatchers.IO) { recovery.ownerPhoneFits() } }
    LaunchedEffect(vm) { vm.refresh() }
    OnLeavingTheApp { vm.clearTyped() }
    val leave = {
        MeetingHandoff.cancelExpected()
        vm.clearTyped()
        onBack()
    }
    ui.problem?.let { problem ->
        RecoveryProblemsScreen(
            problem,
            onTryAgain = {
                // The meeting is still open for these: ask the same friend again.
                if (problem.needsStartAgain) {
                    vm.startOver()
                } else if (problem == RecoveryProblem.FRIEND_CANNOT_HELP || problem == RecoveryProblem.FRIEND_DID_NOT_ANSWER) {
                    vm.meetFriend()
                } else {
                    vm.dismissProblem()
                }
            },
            onStartNew = { vm.dismissProblem(); leave() },
        )
        return
    }
    val waitEndsAt = ui.waitEndsAt
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
            when {
                ui.cancelled -> RecoveryCancelledScreen(onBack = leave)
                waitEndsAt != null -> RecoveryWaitScreen(
                    PendingMove(takesEffectAt = waitEndsAt, newKeyFingerprint = ""),
                    timeLeft = ui.waitLeft(System.currentTimeMillis() / 1000),
                    onBack = leave,
                )
                fits == false -> TooOldForOwner()
                ui.inRecovery -> RecoveryMeetingsScreen(
                    meetings = ui.meetings,
                    resumed = ui.meetings.friendsMet > 0,
                    busy = ui.busy,
                    onMeet = {
                        MeetingHandoff.expectFriend(messenger.meeting()) { vm.meetFriend() }
                        onMeet()
                    },
                )
                ui.started -> RecoveryWordsScreen(
                    typed = ui.typed,
                    note = ui.note,
                    onType = { i, w -> vm.typeWord(i, w) },
                    onNext = { vm.enterWords() },
                )
                else -> RecoveryStartScreen(onRecover = { vm.startRecovery() }, onNew = leave)
            }
        }
        if (waitEndsAt == null && !ui.cancelled) {
            Column(Modifier.padding(horizontal = 24.dp, vertical = 12.dp)) {
                if (ui.inRecovery) {
                    ui.note?.let { Text(it, color = MaterialTheme.colorScheme.onBackground) }
                    if (ui.meetings.allMet && !ui.busy) {
                        WideButton("Start the 48 hours", onClick = { vm.finish() }, modifier = Modifier.fillMaxWidth())
                    }
                    WideOutlinedButton("Start over with the words", onClick = { vm.startOver() }, modifier = Modifier.fillMaxWidth())
                }
                WideOutlinedButton("Back", onClick = leave, modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

/** Keeps one view model for the app's life, so the meeting's screen can come in between. */
private object NewRecoverSession {
    private var recoveryNow: WordsRecovery? = null
    private var model: NewPhoneViewModel? = null

    fun model(recovery: WordsRecovery): NewPhoneViewModel {
        model?.takeIf { recoveryNow === recovery }?.let { return it }
        recoveryNow = recovery
        return NewPhoneViewModel(recovery).also { model = it }
    }
}
