package dev.firl.app

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.collectAsState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.layout.Box
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.ContactCard
import dev.firl.domain.PendingMove
import dev.firl.domain.RecoveryMeetings
import dev.firl.domain.RecoveryProblem
import dev.firl.domain.SetupWordsCheck
import dev.firl.domain.ShareKind
import dev.firl.domain.ShareRequest
import dev.firl.domain.WordsEntry
import dev.firl.domain.WordsPhase
import dev.firl.domain.WordsProgress
import dev.firl.domain.WordsRecovery
import dev.firl.domain.WordsRecoveryProblem
import dev.firl.domain.WordsShape
import dev.firl.feature.recovery.ContactCardScreen
import dev.firl.feature.recovery.ContactCardViewModel
import dev.firl.feature.recovery.FriendApprovalViewModel
import dev.firl.feature.recovery.FriendRequestScreen
import dev.firl.feature.recovery.FriendsEnrolmentScreen
import dev.firl.feature.recovery.NewPhoneViewModel
import dev.firl.feature.recovery.OldPhoneCancelScreen
import dev.firl.feature.recovery.OldPhoneViewModel
import dev.firl.feature.recovery.RecoveryMeetingsScreen
import dev.firl.feature.recovery.RecoveryProblemsScreen
import dev.firl.feature.recovery.RecoveryStartScreen
import dev.firl.feature.recovery.RecoveryCancelledScreen
import dev.firl.feature.recovery.WordsEntryScreen
import dev.firl.feature.recovery.RecoveryWaitScreen
import dev.firl.feature.recovery.RecoveryWordsScreen
import dev.firl.feature.recovery.SetUpWordsScreen
import dev.firl.feature.recovery.WordsRecoveryViewModel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow

/** The demo's screens, in the order of the design canvas. */
private enum class Demo(val label: String) {
    SET_UP("1 Set up"),
    FRIENDS("2 Friends"),
    START("3 Start"),
    WORDS("4 Words"),
    MEETINGS("5 Meetings"),
    WAIT("6 Wait"),
    FRIEND("7 Friend"),
    OLD_PHONE("8 Old phone"),
    CARD("9 Card"),
    PROBLEMS("10 Problems"),
}

/**
 * Dev builds only: the recovery screens on a fake phone, to click through. Nothing is
 * recovered, no friend is asked, and no key is used. The banner says so on every screen.
 */
@Composable
fun RecoveryDemo(onBack: () -> Unit) {
    val phone = remember { DemoRecovery() }
    RecoveryScreens(
        phone = phone,
        title = "Recovery demo",
        banner = "DEMO · a fake phone. Nothing is recovered, no friend is asked, no key is used.",
        onBack = onBack,
    )
}

/**
 * Dev builds only: the same screens on the real core's recovery (ADR 0069), with
 * the phone the app opened. Shows a note instead while no phone is open.
 */
@Composable
fun RealRecovery(port: WordsRecovery?, onBack: () -> Unit) {
    if (port == null) {
        Column(Modifier.fillMaxSize()) {
            FirlTopBar("Recovery (real core)", onBack = onBack)
            Text("Open the phone first: the core's recovery isn't open yet.", modifier = Modifier.padding(16.dp))
        }
        return
    }
    RecoveryScreens(
        phone = port,
        title = "Recovery (real core)",
        banner = "DEV BUILD · the real core. Adding friends needs the words typed in, which this screen does not ask for yet; the old phone's warning and contact cards are not wired.",
        onBack = onBack,
    )
}

@Composable
private fun RecoveryScreens(phone: WordsRecovery, title: String, banner: String, onBack: () -> Unit) {
    var screen by remember { mutableStateOf(Demo.SET_UP) }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar(title, onBack = onBack)
        Column(Modifier.fillMaxWidth().background(Color(0xFF7B1E2C)).padding(12.dp)) {
            Text(banner, color = Color.White, fontSize = 13.sp)
        }
        Row(
            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(8.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Demo.values().forEach { d ->
                WideOutlinedButton(d.label, onClick = { screen = d }, modifier = Modifier)
            }
        }
        Box(Modifier.weight(1f)) { when (screen) {
            Demo.SET_UP -> SetUpDemo(phone, onNext = { screen = Demo.FRIENDS })
            Demo.FRIENDS -> FriendsDemo(phone)
            Demo.START -> StartDemo(phone, onRecover = { screen = Demo.WORDS })
            Demo.WORDS -> WordsDemo(phone, onNext = { screen = Demo.MEETINGS })
            Demo.MEETINGS -> MeetingsDemo(phone, onWait = { screen = Demo.WAIT })
            Demo.WAIT -> WaitDemo(phone)
            Demo.FRIEND -> FriendDemo(phone)
            Demo.OLD_PHONE -> OldPhoneDemo(phone)
            Demo.CARD -> CardDemo(phone)
            Demo.PROBLEMS -> ProblemsDemo(phone)
        } }
    }
}

@Composable
private fun SetUpDemo(phone: WordsRecovery, onNext: () -> Unit) {
    val vm = remember(phone) { WordsRecoveryViewModel(phone) }
    val ui by vm.ui.collectAsState()
    if (ui.words.isEmpty()) {
        Column(Modifier.fillMaxSize().padding(24.dp)) {
            Text("No words yet.", color = MaterialTheme.colorScheme.onBackground)
            Spacer(Modifier.height(12.dp))
            WideButton("Make the words (demo)", onClick = { vm.beginSetup() }, modifier = Modifier.fillMaxWidth())
        }
    } else {
        SetUpWordsScreen(ui.words, confirmed = false, onConfirmedChange = { if (it) vm.wordsConfirmed() }, onContinue = onNext)
    }
}

@Composable
private fun FriendsDemo(phone: WordsRecovery) {
    val vm = remember(phone) { WordsRecoveryViewModel(phone) }
    val ui by vm.ui.collectAsState()
    val names = listOf("Ana", "Sam", "Bo", "Cy", "Di")
    var typing by remember { mutableStateOf(false) }
    // Typed words never outlive this screen.
    DisposableEffect(vm) { onDispose { vm.clearTyped() } }
    if (typing) {
        WordsEntryScreen(
            typed = ui.typed,
            wordCount = ui.progress.shape.wordCount,
            unknownAt = ui.unknownAt,
            problem = ui.entryProblem,
            busy = ui.busy,
            onChange = { vm.typeWords(it) },
            onAddFriend = { vm.addFriendWithTypedWords("demo-${ui.progress.friendsEnrolled + 1}") },
            onBack = { vm.clearTyped(); typing = false },
        )
    } else {
        FriendsEnrolmentScreen(
            progress = ui.progress,
            enrolled = names.take(ui.progress.friendsEnrolled),
            onAddFriend = { typing = true },
            onFinish = { vm.finishEnrolment() },
        )
    }
}

@Composable
private fun StartDemo(phone: WordsRecovery, onRecover: () -> Unit) {
    RecoveryStartScreen(onRecover = { phone.startRecoveryMode(); onRecover() }, onNew = {})
}

@Composable
private fun WordsDemo(phone: WordsRecovery, onNext: () -> Unit) {
    val vm = remember(phone) { NewPhoneViewModel(phone) }
    val ui by vm.ui.collectAsState()
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
            RecoveryWordsScreen(
                typed = ui.typed,
                note = ui.note,
                onType = { i, w -> vm.typeWord(i, w) },
                onNext = { vm.enterWords() },
            )
        }
        (phone as? DemoRecovery)?.let { demo ->
            WideOutlinedButton("Fill in the demo words", onClick = { demo.ownerWords.forEachIndexed { i, w -> vm.typeWord(i, w) } }, modifier = Modifier.fillMaxWidth())
        }
        if (ui.wordsEntered) WideButton("Go to the friends", onClick = onNext, modifier = Modifier.fillMaxWidth())
    }
}

@Composable
private fun MeetingsDemo(phone: WordsRecovery, onWait: () -> Unit) {
    val vm = remember(phone) { NewPhoneViewModel(phone) }
    val ui by vm.ui.collectAsState()
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) {
            RecoveryMeetingsScreen(
                meetings = ui.meetings,
                resumed = ui.meetings.friendsMet > 0,
                busy = ui.busy,
                onMeet = { vm.meetFriend() },
            )
        }
        ui.problem?.let { p -> RecoveryProblemsScreen(p, onTryAgain = { vm.dismissProblem() }, onStartNew = {}) }
        ui.move?.let { WideButton("See the 48-hour wait", onClick = onWait, modifier = Modifier.fillMaxWidth()) }
    }
}

@Composable
private fun WaitDemo(phone: WordsRecovery) {
    val vm = remember(phone) { NewPhoneViewModel(phone) }
    val ui by vm.ui.collectAsState()
    val move = ui.move
    if (ui.cancelled) {
        RecoveryCancelledScreen(onBack = {})
    } else if (move == null) {
        Column(Modifier.fillMaxSize().padding(24.dp)) {
            Text("No move yet: meet three friends first (demo).", color = MaterialTheme.colorScheme.onBackground)
        }
    } else {
        RecoveryWaitScreen(move, timeLeft = "47 hours 58 minutes (demo)", onBack = {})
    }
}

@Composable
private fun FriendDemo(phone: WordsRecovery) {
    val vm = remember(phone) { FriendApprovalViewModel(phone) }
    val ui by vm.ui.collectAsState()
    val req = ui.requests.firstOrNull()
    if (req == null) {
        Column(Modifier.fillMaxSize().padding(24.dp)) {
            Text("No request waiting.", color = MaterialTheme.colorScheme.onBackground)
            (phone as? DemoRecovery)?.let { demo ->
                WideOutlinedButton("Ask for a demo request", onClick = { demo.addDemoRequest(); vm.refresh() }, modifier = Modifier.fillMaxWidth())
            }
        }
    } else {
        FriendRequestScreen(
            askerName = req.request.askerName,
            tooOld = ui.tooOld,
            waiting = req.waiting,
            outcome = req.outcome,
            onApprove = {
                vm.help(req.request.id)
                // The real answer comes from the phone's unlock; the demo answers at once and says so.
                vm.showOutcome(req.request.id, "Demo: answered without an unlock. No piece was used.")
            },
            onNotNow = { vm.decline(req.request.id) },
        )
    }
}

@Composable
private fun OldPhoneDemo(phone: WordsRecovery) {
    val vm = remember(phone) { OldPhoneViewModel(phone) }
    val ui by vm.ui.collectAsState()
    Column(Modifier.fillMaxSize()) {
        if (ui.move == null && !ui.cancelled) {
            (phone as? DemoRecovery)?.let { demo ->
                WideOutlinedButton("Start a pending move (demo)", onClick = { demo.startDemoMove(); vm.refresh() }, modifier = Modifier.fillMaxWidth())
            }
        }
        if (ui.cancelled) {
            Text("Cancelled (demo). The move is off.", color = MaterialTheme.colorScheme.onBackground, modifier = Modifier.padding(24.dp))
        } else if (ui.move != null) {
            Box(Modifier.weight(1f)) {
                OldPhoneCancelScreen(
                    timeLeft = ui.timeLeft(now = System.currentTimeMillis() / 1000),
                    busy = ui.busy,
                    problem = ui.problem,
                    onCancel = { vm.cancel() },
                    onLetGoThrough = { vm.keep() },
                )
            }
        }
    }
}

@Composable
private fun CardDemo(phone: WordsRecovery) {
    val vm = remember(phone) { ContactCardViewModel(phone) }
    val ui by vm.ui.collectAsState()
    val card = ui.cards.firstOrNull()
    Column(Modifier.fillMaxSize()) {
        (phone as? DemoRecovery)?.let { demo ->
            WideOutlinedButton("Receive a card (demo)", onClick = { demo.addDemoCard() }, modifier = Modifier.fillMaxWidth())
        }
        if (card != null) {
            Box(Modifier.weight(1f)) {
                ContactCardScreen(
                    card = card,
                    waiting = card.id in ui.waiting,
                    reported = card.id in ui.reported,
                    onCheckAndWait = { vm.checkAndWait(card.id) },
                    onReport = { vm.reportProblem(card.id) },
                )
            }
        }
    }
}

@Composable
private fun ProblemsDemo(phone: WordsRecovery) {
    var shown by remember { mutableStateOf(RecoveryProblem.WRONG_WORDS) }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            RecoveryProblem.values().forEach { p ->
                WideOutlinedButton(p.name.lowercase().replace('_', ' '), onClick = { shown = p }, modifier = Modifier)
            }
        }
        Box(Modifier.weight(1f)) { RecoveryProblemsScreen(shown, onTryAgain = {}, onStartNew = {}) }
    }
}

/**
 * The fake phone for the demo: keeps everything in memory and answers at once. A demo
 * of the states only; it is not the phone's recovery and must never be shipped.
 */
private class DemoRecovery : WordsRecovery {
    val ownerWords: List<String> = List(6) { "word${it + 1}" }
    private var progressNow = WordsProgress.NOT_SET_UP
    private var recoveryMode = false
    private var meetingsNow = RecoveryMeetings(3, listOf(null, null, null))
    private var moveNow: PendingMove? = null
    private var recoveryWords: List<String>? = null
    private val cards = mutableListOf<ContactCard>()
    private val requests = mutableListOf<ShareRequest>()
    private val changedFlow = MutableSharedFlow<Unit>(extraBufferCapacity = 8)
    var problemNext: RecoveryProblem? = null

    override val changes: Flow<Unit> get() = changedFlow

    override fun progress(): WordsProgress = progressNow
    override fun setShape(shape: WordsShape) { progressNow = progressNow.copy(shape = shape) }
    override suspend fun beginSetup(): List<String> {
        progressNow = progressNow.copy(phase = WordsPhase.ENROLLING, friendsEnrolled = 0)
        return ownerWords
    }
    override suspend fun enrolFriend(contactId: String, words: List<String>) {
        check(words == ownerWords) { "the words don't match" }
        progressNow = progressNow.copy(friendsEnrolled = progressNow.friendsEnrolled + 1)
    }
    override suspend fun finishEnrolment() {
        check(progressNow.canFinish) { "too few friends" }
        progressNow = progressNow.copy(phase = WordsPhase.READY, enrolmentEndsAt = null)
    }
    override fun shareRequests(): List<ShareRequest> = requests.toList()
    override fun answerShareRequest(id: String) = Unit
    override fun declineShareRequest(id: String) { requests.removeAll { it.id == id } }

    override fun inRecoveryMode(): Boolean = recoveryMode
    override fun startRecoveryMode() { recoveryMode = true }
    override fun meetings(): RecoveryMeetings = meetingsNow
    override suspend fun enterRecoveryWords(words: List<String>) {
        check(words.size == 6) { "six words" }
        recoveryWords = words
    }
    override suspend fun holdInMeeting() = Unit

    override suspend fun askInMeeting() = Unit

    override suspend fun meetFriend() {
        problemNext?.let { problemNext = null; throw WordsRecoveryProblem(it) }
        check(recoveryWords != null) { "the words aren't entered" }
        val index = meetingsNow.metOn.indexOfFirst { it == null }
        check(index >= 0) { "all friends are met" }
        meetingsNow = meetingsNow.copy(metOn = meetingsNow.metOn.toMutableList().also { it[index] = 1L })
        if (meetingsNow.allMet) moveNow = PendingMove(takesEffectAt = System.currentTimeMillis() / 1000 + 48 * 3600, newKeyFingerprint = "7F3A 91C2 B4E0 (demo)")
    }
    override fun pendingMove(): PendingMove? = moveNow
    override fun moveCancelled(): Boolean = false
    override suspend fun cancelMove() { moveNow = null }
    override suspend fun keepPendingMove() { moveNow = null }
    override fun contactCards(): List<ContactCard> = cards.toList()
    override fun acceptContactCard(id: String) { cards.removeAll { it.id == id } }
    override fun friendCanKeepPiece(): Boolean = true

    override suspend fun wordsFitSetup(words: List<String>): SetupWordsCheck =
        if (words == ownerWords) SetupWordsCheck.FITS else SetupWordsCheck.NOT_THESE_WORDS

    override fun checkWords(words: List<String>, wanted: Int): WordsEntry {
        val unknown = words.indices.filter { words[it].isBlank() }.map { it + 1 }
        return WordsEntry(wanted, unknown, complete = words.size == wanted && unknown.isEmpty())
    }

    fun addDemoRequest() { requests += ShareRequest("demo-req", "Mia", ShareKind.RECOVER) }
    fun startDemoMove() { moveNow = PendingMove(System.currentTimeMillis() / 1000 + 48 * 3600 - 2 * 60, "7F3A 91C2 B4E0 (demo)") }
    fun addDemoCard() {
        cards += ContactCard("demo-card", "Mia", "7F3A 91C2 B4E0", passedOnBy = "Sam", takesEffectAt = System.currentTimeMillis() / 1000 + 48 * 3600)
    }
}
