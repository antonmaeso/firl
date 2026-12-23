package dev.firl.app

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.Messenger
import dev.firl.domain.WordsPhase
import dev.firl.domain.WordsShape
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.koin.compose.koinInject
import dev.firl.domain.WordsRecovery
import dev.firl.feature.recovery.ChangeFriendsScreen
import dev.firl.feature.recovery.FriendsEnrolmentScreen
import dev.firl.feature.recovery.SetUpWordsScreen
import dev.firl.feature.recovery.WordsEntryScreen
import dev.firl.feature.recovery.WordsRecoveryViewModel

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
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by vm.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    var typing by remember { mutableStateOf(false) }
    var written by remember { mutableStateOf(false) }
    var changing by remember { mutableStateOf(false) }
    val newWords = { shape: WordsShape ->
        changing = false
        vm.beginSetup(shape)
    }
    val messenger = koinInject<Messenger>()
    val fits by produceState<Boolean?>(null, recovery) { value = withContext(Dispatchers.IO) { recovery.ownerPhoneFits() } }
    // The contacts get this phone's recovery cert in the background, with no event.
    WhileShown(vm) { vm.refresh() }
    OnLeavingTheApp { if (typing) vm.clearTyped() }
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
            when {
                ui.words.isNotEmpty() -> SetUpWordsScreen(
                    ui.words,
                    confirmed = written,
                    onConfirmedChange = { written = it },
                    // Not on the tick alone: the words are gone for good after this.
                    onContinue = { if (written) { written = false; vm.wordsConfirmed() } },
                )
                fits == false -> TooOldForOwner()
                changing -> ChangeFriendsScreen(
                    ui.progress,
                    onNewWords = { newWords(WordsShape.DEFAULT) },
                    others = { TestShapes(onPick = newWords) },
                )
                ui.progress.phase == WordsPhase.NOT_SET_UP -> Column(Modifier.fillMaxSize().padding(24.dp)) {
                    // The new words were made but this phone's unlock was refused: they don't count.
                    if (ui.progress.replacing) {
                        Text(
                            "The new words weren't saved on this phone, so they don't count. Your earlier words and friends still work.",
                            color = MaterialTheme.colorScheme.onBackground,
                        )
                        WideOutlinedButton(
                            "Keep my earlier setup",
                            onClick = { vm.keepEarlierSetup() },
                            modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                        )
                    }
                    Text(
                        "firl makes six secret words. You write them on paper: they're shown once and firl doesn't keep them. " +
                            "Then you add 3 to 5 friends in person, on any day, and each keeps a piece. " +
                            "To come back on a new phone you need your words and 3 of those friends.",
                        color = MaterialTheme.colorScheme.onBackground,
                        modifier = Modifier.padding(bottom = 24.dp),
                    )
                    WideButton("Make the words", onClick = { vm.beginSetup(WordsShape.DEFAULT) }, modifier = Modifier.fillMaxWidth())
                    Spacer(Modifier.height(12.dp))
                    TestShapes(onPick = { vm.beginSetup(it) })
                }
                ui.progress.phase == WordsPhase.READY -> Column(Modifier.fillMaxSize().padding(24.dp)) {
                    val waiting = ui.progress.contactsWaiting
                    Text(if (waiting == 0) "Recovery works" else "Almost ready", style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onBackground)
                    Text(
                        if (waiting == 0) {
                            "${ui.progress.friendsEnrolled} friends added, and all your contacts can follow you to a new phone."
                        } else {
                            "${if (waiting == 1) "1 contact doesn't" else "$waiting contacts don't"} know about your recovery yet. " +
                                "Keep firl open for a few minutes, here and on their phones."
                        },
                        color = MaterialTheme.colorScheme.onBackground,
                        modifier = Modifier.padding(top = 12.dp, bottom = 24.dp),
                    )
                    WideOutlinedButton("Change friends or words", onClick = { changing = true }, modifier = Modifier.fillMaxWidth())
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
                            MeetingHandoff.expectFriend(messenger.meeting()) { id ->
                                typing = false
                                vm.addFriendWithTypedWords(id)
                            }
                            onMeet()
                        }
                    },
                    onBack = { MeetingHandoff.cancelExpected(); vm.clearTyped(); typing = false },
                )
                else -> FriendsEnrolmentScreen(
                    progress = ui.progress,
                    enrolled = List(ui.progress.friendsEnrolled) { "Friend ${it + 1}" },
                    onAddFriend = { typing = true },
                    onFinish = { vm.finishEnrolment() },
                    onStartOver = { changing = true },
                    onKeepEarlier = { vm.keepEarlierSetup() },
                )
            }
        }
        ui.problem?.let { Text(it, color = MaterialTheme.colorScheme.onBackground, modifier = Modifier.padding(horizontal = 24.dp)) }
        // The words' screen has its own Back, and needs the room.
        val entering = typing && ui.words.isEmpty() && ui.progress.phase == WordsPhase.ENROLLING
        if (!entering) WideOutlinedButton(
            "Back",
            onClick = {
                MeetingHandoff.cancelExpected()
                vm.clearTyped()
                if (changing) changing = false else onBack()
            },
            modifier = Modifier.fillMaxWidth().padding(24.dp),
        )
    }
}

/** Android 9 or 10 without a fingerprint the keystore accepts for each use (ADR 0069). */
@Composable
internal fun TooOldForOwner() {
    Column(Modifier.fillMaxSize().padding(24.dp)) {
        Text(
            "This phone can't keep a recovery key yet. On Android 9 and 10 it needs a fingerprint, not only a PIN: " +
                "add one in the phone's Settings, then come back. If you already did, its sensor isn't strong enough, " +
                "and you need a phone with Android 11 or later.",
            color = MaterialTheme.colorScheme.onBackground,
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
