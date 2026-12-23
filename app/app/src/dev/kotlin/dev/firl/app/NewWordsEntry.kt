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
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.Messenger
import dev.firl.domain.WordsPhase
import dev.firl.domain.WordsShape
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.koin.compose.koinInject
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
                    confirmed = false,
                    onConfirmedChange = { if (it) vm.wordsConfirmed() },
                    onContinue = {},
                )
                fits == false -> TooOldForOwner()
                ui.progress.phase == WordsPhase.NOT_SET_UP -> Column(Modifier.fillMaxSize().padding(24.dp)) {
                    WideButton("Make the words", onClick = { vm.beginSetup(WordsShape.DEFAULT) }, modifier = Modifier.fillMaxWidth())
                    Spacer(Modifier.height(12.dp))
                    // Dev builds only (scripts/check-release-apk.sh looks for this text): the release core refuses it.
                    WideOutlinedButton("Test with 2 friends", onClick = { vm.beginSetup(TWO_FRIENDS) }, modifier = Modifier.fillMaxWidth())
                    Text(
                        "For testing with three phones: both friends are needed to recover. A real setup has 3 to 5 friends.",
                        color = MaterialTheme.colorScheme.onBackground,
                        modifier = Modifier.padding(top = 8.dp),
                    )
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
                        modifier = Modifier.padding(top = 12.dp),
                    )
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

/** The three-phone test's shape: both friends are needed. Only the dev core accepts it. */
private val TWO_FRIENDS = WordsShape(friendsChosen = 2, wordCount = WordsShape.DEFAULT.wordCount)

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
