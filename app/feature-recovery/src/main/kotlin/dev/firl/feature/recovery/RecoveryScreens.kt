package dev.firl.feature.recovery

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.ContactCard
import dev.firl.domain.PendingMove
import dev.firl.domain.RecoveryMeetings
import dev.firl.domain.RecoveryProblem
import dev.firl.domain.WordsProgress
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.Dispatchers

/**
 * The recovery screens follow the design canvas (set up words, add friends, the new phone's
 * start, words, meetings and wait, the old phone's cancel, the contact's card, and the
 * problems screen). The wording is the canvas's; the states come from the view models.
 * No screen lists the other recovery friends, and no wording calls a missing friend a failure.
 */
internal object RecoveryPalette {
    val Paper = Color(0xFFF5F1E6)
    val Card = Color(0xFFFFFDF7)
    val Line = Color(0xFFE2D8C1)
    val Ink = Color(0xFF14213D)
    val Muted = Color(0xFF4E5568)
    val Burgundy = Color(0xFF7B1E2C)
    val Gold = Color(0xFFC9A43A)
}

@Composable
private fun Heading(step: String?, title: String) {
    if (step != null) {
        Text(step, color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 12.sp)
    }
    Text(title, color = RecoveryPalette.Ink, fontWeight = FontWeight.Bold, fontSize = 28.sp, lineHeight = 34.sp)
}

@Composable
private fun Panel(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Column(
        modifier.fillMaxWidth()
            .background(RecoveryPalette.Card, RoundedCornerShape(12.dp))
            .border(1.dp, RecoveryPalette.Line, RoundedCornerShape(12.dp))
            .padding(14.dp),
    ) { content() }
}

/** What is wrong shows above the button, at the end: a small screen scrolls to it, so a tap never seems to do nothing. */
@Composable
private fun ScrollToEndOn(message: Any?, scroll: ScrollState) = LaunchedEffect(message) {
    if (message == null) return@LaunchedEffect
    withFrameNanos { } // the message has its place first
    scroll.animateScrollTo(scroll.maxValue)
}

@Composable
private fun Body(text: String, color: Color = RecoveryPalette.Ink) {
    Text(text, color = color, fontSize = 15.sp, lineHeight = 22.sp)
}

/** Progress as segments, read out as "2 of 3 friends met" (never an error). */
@Composable
private fun Segments(met: Int, of: Int) {
    Row(
        Modifier.fillMaxWidth().semantics { contentDescription = "$met of $of friends met" },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        repeat(of) { i ->
            Spacer(
                Modifier.weight(1f).height(10.dp)
                    .background(if (i < met) RecoveryPalette.Gold else Color.Transparent, RoundedCornerShape(5.dp))
                    .border(1.5.dp, RecoveryPalette.Ink, RoundedCornerShape(5.dp)),
            )
        }
    }
}

/** Screen 1 of 11: the six words, written down once. */
@Composable
fun SetUpWordsScreen(
    words: List<String>,
    confirmed: Boolean,
    onConfirmedChange: (Boolean) -> Unit,
    onContinue: () -> Unit,
) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("STEP 1 OF 2 · SET UP RECOVERY", "Write down these ${words.size} words")
        Body("Keep them on paper, somewhere safe. You need all ${words.size}, in order, to recover this account. firl cannot show them again.")
        words.chunked(2).forEachIndexed { row, pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                pair.forEachIndexed { col, word ->
                    // Half the row each: a panel alone takes it all, and the second word was never seen.
                    Panel(Modifier.weight(1f)) {
                        Text("${row * 2 + col + 1}", color = RecoveryPalette.Burgundy, fontSize = 12.sp)
                        Text(word, color = RecoveryPalette.Ink, fontSize = 14.sp, modifier = Modifier.testTag("word-${row * 2 + col + 1}").semantics { contentDescription = "Word ${row * 2 + col + 1}, $word" })
                    }
                }
            }
        }
        Panel {
            Body("Keep your friends’ names somewhere else. Write down who they are, but never on the same paper as these words.")
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(checked = confirmed, onCheckedChange = onConfirmedChange, modifier = Modifier.testTag("words-written"))
            Text("I have written all ${words.size} words down", color = RecoveryPalette.Ink, fontSize = 15.sp)
        }
        Spacer(Modifier.weight(1f))
        WideButton("Continue", onClick = onContinue, modifier = Modifier.fillMaxWidth())
    }
}

/** Screen 2 of 11: the owner adds friends one at a time, on any day. */
@Composable
fun FriendsEnrolmentScreen(
    progress: WordsProgress,
    enrolled: List<String>,
    onAddFriend: () -> Unit,
    onFinish: () -> Unit,
    /** New words and friends from the start: the paper is lost, or the friends change. */
    onStartOver: (() -> Unit)? = null,
    /** Back to the setup this one replaces; shown only while it still works. */
    onKeepEarlier: (() -> Unit)? = null,
) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("STEP 2 OF 2 · FRIENDS", "Add your friends")
        if (progress.recoveryPossible) {
            Panel { Body("Recovery works. You can add more friends, or finish now.") }
        } else if (progress.replacing) {
            Panel {
                Body("Your earlier words and friends still work. The new ones take over once you add ${progress.friendsNeeded} friends.")
            }
        } else {
            Panel {
                Text("No recovery yet.", color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                Body("Add at least ${progress.friendsNeeded} friends to turn recovery on.")
            }
        }
        Segments(met = progress.friendsEnrolled, of = progress.shape.friendsChosen)
        Text(
            "${progress.friendsEnrolled} of ${progress.shape.friendsChosen} added · ${progress.friendsNeeded} needed",
            color = RecoveryPalette.Ink,
            fontSize = 14.sp,
        )
        enrolled.forEachIndexed { i, name ->
            Panel {
                Text("$name", color = RecoveryPalette.Ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                Text("✓ Enrolled", color = RecoveryPalette.Ink, fontSize = 14.sp)
            }
        }
        Spacer(Modifier.weight(1f))
        WideButton("Add a friend in person", onClick = onAddFriend, modifier = Modifier.fillMaxWidth())
        WideOutlinedButton(
            "Finish with ${progress.friendsEnrolled} friends (needs ${progress.friendsNeeded} added)",
            onClick = { if (progress.canFinish) onFinish() },
            modifier = Modifier.fillMaxWidth(),
        )
        if (progress.replacing && onKeepEarlier != null) {
            WideOutlinedButton("Keep my earlier setup", onClick = onKeepEarlier, modifier = Modifier.fillMaxWidth())
        }
        if (onStartOver != null) {
            WideOutlinedButton("Start over with new words", onClick = onStartOver, modifier = Modifier.fillMaxWidth())
        }
        Text(
            "Friends can be met on different days, and progress is saved on this phone. Choose friends who don’t know each other.",
            color = RecoveryPalette.Muted,
            fontSize = 12.sp,
            lineHeight = 18.sp,
        )
    }
}

/**
 * Before new words are made for someone who has a setup (ADR 0069: changing friends is a new setup). Says what
 * happens to the words and friends of today. [others] is for the dev build's test shapes.
 */
@Composable
fun ChangeFriendsScreen(progress: WordsProgress, onNewWords: () -> Unit, others: @Composable () -> Unit = {}) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("NEW SETUP", "Change friends or words")
        Body("firl makes six new words, and you add 3 to 5 friends in person again. Friends you want to keep are added again too.")
        Panel {
            if (progress.somethingWorks) {
                Body(
                    "The words and friends that work now keep working until you have added enough new friends, and for two days after that. " +
                        "Keep the old paper until then.",
                )
            } else {
                Body("The words you wrote down stop counting, and so do the friends added so far.")
            }
        }
        Spacer(Modifier.weight(1f))
        WideButton("Make new words", onClick = onNewWords, modifier = Modifier.fillMaxWidth())
        others()
    }
}

/**
 * Before a friend comes: the owner types the words. They stay on this phone, in memory, until
 * this friend is added or the screen closes. Nothing is sent unless every word is in the list
 * and the words are the ones of this setup. The caller drops the words when the app goes to the
 * background; opening the meeting's screen must keep them, as the friend is added after it.
 */
@Composable
fun WordsEntryScreen(
    typed: List<String>,
    wordCount: Int,
    unknownAt: List<Int>,
    problem: WordsEntryProblem?,
    busy: Boolean,
    onChange: (List<String>) -> Unit,
    onAddFriend: () -> Unit,
    onBack: () -> Unit,
) {
    val words = List(wordCount) { typed.getOrElse(it) { "" } }
    val scroll = rememberScrollState()
    ScrollToEndOn(problem, scroll)
    Column(
        Modifier.fillMaxSize().verticalScroll(scroll).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("FRIEND · WORDS", "Type your words")
        Body("Type the words you wrote down, before your friend is with you. They stay on this phone only until this friend is added.")
        // Two to a row, as on the new phone: with the keyboard up, a small screen has room for little more.
        words.chunked(2).forEachIndexed { row, pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                pair.forEachIndexed { col, word ->
                    val i = row * 2 + col
                    OutlinedTextField(
                        value = word,
                        onValueChange = { v -> onChange(words.toMutableList().also { it[i] = v }) },
                        label = { Text("Word ${i + 1}") },
                        singleLine = true,
                        isError = (i + 1) in unknownAt,
                        // 🔒 No suggestions, and nothing learned by the keyboard (K146).
                        keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = KeyboardType.Password),
                        modifier = Modifier.weight(1f).testTag("type-${i + 1}"),
                    )
                }
            }
        }
        when (problem) {
            WordsEntryProblem.NOT_IN_LIST -> Panel {
                Body("Word ${unknownAt.joinToString(", ")} isn’t in the word list. Check it against your paper. Nothing was sent.")
            }
            WordsEntryProblem.NOT_THESE_WORDS -> Panel {
                Body("These aren’t the words you chose. Check them against your paper and type them again. Nothing was sent.")
            }
            null -> Unit
        }
        Spacer(Modifier.weight(1f))
        WideButton("Add this friend", onClick = { if (!busy) onAddFriend() }, modifier = Modifier.fillMaxWidth())
        WideOutlinedButton("Back", onClick = onBack, modifier = Modifier.fillMaxWidth())
    }
}

/** A friend's phone: a request to help one recovery, answered with this phone's unlock. */
@Composable
fun FriendRequestScreen(
    askerName: String,
    waiting: Boolean,
    outcome: String?,
    onApprove: () -> Unit,
    onNotNow: () -> Unit,
    /** This phone is too old to keep a piece: approval is replaced by the reason (ADR 0069). */
    tooOld: Boolean = false,
    /** The asker is choosing this phone as a recovery friend, not recovering. */
    enrolling: Boolean = false,
) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (enrolling) {
            Heading("FRIEND’S PHONE · REQUEST", "Be a recovery friend for $askerName?")
            Body("$askerName is choosing you to help if they lose their phone. Only say yes if you are with $askerName in person.")
            Panel {
                Body("Your phone will keep a recovery piece for $askerName. It can’t open their account, and it never learns the words.", RecoveryPalette.Muted)
            }
        } else {
            Heading("FRIEND’S PHONE · REQUEST", "Help $askerName recover?")
            Body("$askerName is recovering an account on a new phone. Only say yes if you are with $askerName in person and you know it’s really $askerName.")
            Panel {
                Body("Your phone holds a recovery piece for this account. It answers this one request with your fingerprint or PIN, and it never learns the words.", RecoveryPalette.Muted)
            }
        }
        Spacer(Modifier.weight(1f))
        when {
            outcome != null -> Body(outcome)
            waiting -> {
                Body("Waiting for your unlock…", RecoveryPalette.Muted)
                // A dismissed prompt gives no answer: the person can bring it back.
                WideOutlinedButton("Ask for my unlock again", onClick = onApprove, modifier = Modifier.fillMaxWidth())
            }
            else -> {
                if (tooOld) {
                    Panel { Body(TOO_OLD_FOR_FRIEND) }
                } else {
                    WideButton("Approve", onClick = onApprove, modifier = Modifier.fillMaxWidth())
                }
                WideOutlinedButton("Not now", onClick = onNotNow, modifier = Modifier.fillMaxWidth())
            }
        }
        Text("This approval works once. Each friend approves separately.", color = RecoveryPalette.Muted, fontSize = 12.sp)
    }
}

/** Screen 3 of 11: the first screen after install or a reset. */
@Composable
fun RecoveryStartScreen(onRecover: () -> Unit, onNew: () -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading(null, "Do you already have an account?")
        Body("You see this the first time you open firl, and after you reset the app.")
        Panel {
            Text("New to firl", color = RecoveryPalette.Ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
            Text("Choose your name and start adding friends.", color = RecoveryPalette.Muted, fontSize = 14.sp)
        }
        Panel {
            Text("Lost or changed your phone", color = RecoveryPalette.Ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
            Text("Recover with your six words and three of your friends. You don’t need your old phone.", color = RecoveryPalette.Muted, fontSize = 14.sp)
        }
        Spacer(Modifier.weight(1f))
        WideButton("Recover my account", onClick = onRecover, modifier = Modifier.fillMaxWidth())
        WideOutlinedButton("Start a new account", onClick = onNew, modifier = Modifier.fillMaxWidth())
    }
}

/** Screen 4 of 11: the six words, typed once on the new phone. */
@Composable
fun RecoveryWordsScreen(
    typed: List<String>,
    note: String?,
    onType: (Int, String) -> Unit,
    onNext: () -> Unit,
) {
    val scroll = rememberScrollState()
    ScrollToEndOn(note, scroll)
    Column(
        Modifier.fillMaxSize().verticalScroll(scroll).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("STEP 1 OF 3 · YOUR WORDS", "Enter your six words")
        Body("Type them in the order on your paper. You do this once, before you meet your friends.")
        typed.chunked(2).forEachIndexed { row, pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                pair.forEachIndexed { col, word ->
                    val index = row * 2 + col
                    OutlinedTextField(
                        value = word,
                        onValueChange = { onType(index, it) },
                        label = { Text("Word ${index + 1}") },
                        singleLine = true,
                        keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = KeyboardType.Password),
                        modifier = Modifier.weight(1f).testTag("type-${index + 1}"),
                    )
                }
            }
        }
        Panel {
            Body("Check them carefully. firl can only tell if a word is wrong after three friends have helped.")
        }
        note?.let { Text(it, color = RecoveryPalette.Burgundy, fontSize = 14.sp) }
        Spacer(Modifier.weight(1f))
        WideButton("Next: meet your friends", onClick = onNext, modifier = Modifier.fillMaxWidth())
        Text("Your words stay on this phone. Your friends never see them.", color = RecoveryPalette.Muted, fontSize = 13.sp)
    }
}

/**
 * Screens 5 and 6 of 11: friends met so far. [resumed] shows the "Welcome back" wording after a
 * restart; the same screen otherwise. Friends are shown by number, never by name.
 */
@Composable
fun RecoveryMeetingsScreen(meetings: RecoveryMeetings, resumed: Boolean, busy: Boolean, onMeet: () -> Unit) {
    val left = meetings.friendsNeeded - meetings.friendsMet
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // How many are needed comes from the first friend's phone.
        val known = meetings.friendsNeeded > 0
        Heading("STEP 2 OF 3 · YOUR FRIENDS", if (!known) "Meet your first friend" else if (resumed) "Welcome back. $left friend${if (left == 1) "" else "s"} to go" else "${meetings.friendsMet} of ${meetings.friendsNeeded} friends met")
        Body(
            if (resumed) "Your progress is saved on this phone. firl opens here until recovery is finished."
            else "Meet your friends one at a time, on any day and in any place. They don’t need to know each other.",
        )
        Body("First, your friend opens “Help a friend recover” on their phone and picks your old name.")
        if (known) Segments(met = meetings.friendsMet, of = meetings.friendsNeeded)
        meetings.metOn.forEachIndexed { i, on ->
            Panel {
                Text(
                    if (on != null) "✓ Friend ${i + 1}" else "Friend ${i + 1}",
                    color = RecoveryPalette.Ink,
                    fontWeight = FontWeight.Bold,
                    fontSize = 14.sp,
                )
                Text(if (on != null) "Helped" else "Not met yet", color = RecoveryPalette.Muted, fontSize = 14.sp)
            }
        }
        Spacer(Modifier.weight(1f))
        WideButton(if (busy) "Waiting for your friend…" else "Meet a friend", onClick = { if (!busy) onMeet() }, modifier = Modifier.fillMaxWidth())
        Text(
            "Not sure who your friends are? Check the names you wrote down at setup.",
            color = RecoveryPalette.Muted,
            fontSize = 13.sp,
        )
    }
}

/** Screen 7 of 11: the 48-hour wait on the new phone. */
@Composable
fun RecoveryWaitScreen(move: PendingMove, timeLeft: String?, onBack: () -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("STEP 3 OF 3 · WAIT", "Takes effect in 48 hours")
        Body("This phone is asking to take over the account. It takes effect unless the old phone cancels it${timeLeft?.let { " ($it left)" } ?: ""}.")
        if (move.newKeyFingerprint.isNotBlank()) Panel {
            Text("New key", color = RecoveryPalette.Ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
            Text(move.newKeyFingerprint, color = RecoveryPalette.Ink, fontSize = 14.sp)
        }
        Panel {
            Body(
                "Each contact and each chat counts its own 48 hours, from when someone there first sees this. " +
                    "So your chats come back one by one, and some take longer.",
            )
        }
        Text("Keep this phone on. You can close the app and come back to check.", color = RecoveryPalette.Muted, fontSize = 12.sp)
        Spacer(Modifier.weight(1f))
        WideOutlinedButton("Back", onClick = onBack, modifier = Modifier.fillMaxWidth())
    }
}

/** The old phone cancelled the move: this recovery has stopped, and nothing changed on the account. */
@Composable
fun RecoveryCancelledScreen(onBack: () -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("STEP 3 OF 3 · STOPPED", "The old phone cancelled this")
        Body("Recovery has stopped. Nothing changed on your account, and the old phone keeps it.")
        Body("To try again, start a new recovery and meet your friends again.")
        Spacer(Modifier.weight(1f))
        WideOutlinedButton("Back", onClick = onBack, modifier = Modifier.fillMaxWidth())
    }
}

/** Screen 8 of 11: the old phone's warning and cancel. */
@Composable
fun OldPhoneCancelScreen(
    timeLeft: String?,
    busy: Boolean,
    problem: String?,
    onCancel: () -> Unit,
    onLetGoThrough: () -> Unit,
) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("OLD PHONE · WARNING", "Someone asked to move this account")
        Body("Someone used your words and your friends’ help to move this account. It takes effect in ${timeLeft ?: "48 hours"}.")
        Panel {
            Body("If this wasn’t you, stop it now. Stopping uses this phone’s fingerprint or PIN.")
        }
        problem?.let { Text(it, color = RecoveryPalette.Burgundy, fontSize = 14.sp) }
        Spacer(Modifier.weight(1f))
        WideButton(if (busy) "Waiting for your unlock…" else "Stop this", onClick = onCancel, modifier = Modifier.fillMaxWidth())
        WideOutlinedButton("This is me", onClick = onLetGoThrough, modifier = Modifier.fillMaxWidth())
    }
}

/** Screen 9 of 11: a contact's recovery card. */
@Composable
fun ContactCardScreen(
    card: ContactCard,
    waiting: Boolean,
    reported: Boolean,
    onCheckAndWait: () -> Unit,
    onReport: () -> Unit,
) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading("CONTACT · RECOVERY CARD", "${card.personName} moved to a new phone")
        Panel {
            Text("Signed card", color = RecoveryPalette.Ink, fontWeight = FontWeight.Bold, fontSize = 14.sp)
            Text("New key ${card.newKeyFingerprint}", color = RecoveryPalette.Ink, fontSize = 14.sp)
            Text("firl checked it against the recovery key ${card.personName} set up.", color = RecoveryPalette.Muted, fontSize = 14.sp)
        }
        card.passedOnBy?.let { by ->
            Panel { Body("Passed on by $by, who shares a chat with ${card.personName}.") }
        }
        Body("Takes effect in 48 hours. Your chats stay as they are until then.")
        if (reported) Text("Reported. Nothing has changed.", color = RecoveryPalette.Burgundy, fontSize = 14.sp)
        Spacer(Modifier.weight(1f))
        if (waiting) {
            Body("Waiting the 48 hours.", RecoveryPalette.Muted)
        } else {
            WideButton("Check and wait", onClick = onCheckAndWait, modifier = Modifier.fillMaxWidth())
        }
        WideOutlinedButton("Report a problem", onClick = onReport, modifier = Modifier.fillMaxWidth())
    }
}

/** Screen 10 of 11: when it goes wrong. Only the kinds the design names. */
@Composable
fun RecoveryProblemsScreen(problem: RecoveryProblem, onTryAgain: () -> Unit, onStartNew: () -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Heading(null, "Recovery did not work")
        when (problem) {
            RecoveryProblem.WRONG_WORDS -> Panel {
                Text("WRONG WORDS", color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                Body("Your friends’ pieces don’t fit these words. Check them against your paper, then meet your friends again. Nothing has changed on your account.")
            }
            RecoveryProblem.FRIEND_CANNOT_HELP -> Panel {
                Text("A FRIEND CAN’T HELP", color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                Body("Ask your friend to open “Help a friend recover” and pick your old name, then try again. If they did, their phone no longer holds a piece, for example because it was reset: meet a different friend, any day. The friends you’ve already met still count.")
            }
            RecoveryProblem.FRIEND_TOO_OLD -> Panel {
                Text("A FRIEND’S PHONE IS TOO OLD", color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                Body("That friend’s phone is Android 9 or 10, so it can’t keep a recovery piece. Choose another friend. Nothing has changed on your account.")
            }
            RecoveryProblem.FRIEND_DID_NOT_ANSWER -> Panel {
                Text("NO ANSWER YET", color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                Body("Your friend didn’t approve on their phone in time. Stay together, ask them to approve, then try again.")
            }
            RecoveryProblem.SAVED_IN_OLDER_VERSION -> Panel {
                Text("FIRL HAS CHANGED SINCE", color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                Body("You started this recovery in an older version of firl, so it can’t go on. Start again with your words, then meet your friends again.")
            }
            RecoveryProblem.SAVED_IS_DAMAGED -> Panel {
                Text("THE SAVED RECOVERY CAN’T BE READ", color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                Body("This can happen when the phone’s screen lock or fingerprints changed. Start again with your words, then meet your friends again.")
            }
            RecoveryProblem.CANNOT_RECOVER -> Panel {
                Text("CAN’T RECOVER", color = RecoveryPalette.Burgundy, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                Body("The words are lost, or fewer than 3 friends were set up. This account cannot be recovered.")
            }
        }
        Spacer(Modifier.weight(1f))
        if (problem != RecoveryProblem.CANNOT_RECOVER) {
            WideButton(if (problem.needsStartAgain) "Start again" else "Try again", onClick = onTryAgain, modifier = Modifier.fillMaxWidth())
        }
        WideOutlinedButton(if (problem.needsStartAgain) "Not now" else "Start a new account", onClick = onStartNew, modifier = Modifier.fillMaxWidth())
    }
}

/**
 * The words screen, fed by its view model. Text fields read the model on the main thread
 * at once, so a letter typed in between isn't lost (architecture rule, see ModuleRulesTest).
 */
@Composable
fun RecoveryWordsRoute(model: NewPhoneViewModel, onNext: () -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    RecoveryWordsScreen(
        typed = ui.typed,
        note = ui.note,
        onType = { i, w -> model.typeWord(i, w) },
        onNext = { model.enterWords() },
    )
}
