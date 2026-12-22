package dev.firl.feature.meet

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.FirlIcons
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.NoteCard
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.StatusChip
import dev.firl.designsystem.Steps
import dev.firl.designsystem.ToggleChip
import dev.firl.designsystem.TouchPicture
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.Emoji
import dev.firl.domain.Person
import dev.firl.platform.PhoneTouch
import dev.firl.platform.QrScanner
import dev.firl.platform.TouchState
import kotlinx.coroutines.Dispatchers

/** What the touch part of the Meet screen says: a title, an explanation and, when it listens, a chip. */
internal data class TouchWords(val title: String, val explain: String, val chip: String? = null)

/** After a refused meeting, on either phone: the person goes on when they want to. */
internal val PAUSED = TouchWords(
    "Meeting stopped",
    "Nothing was kept. To meet, both tap Start touch and hold the phones together.",
)

/** The words for [touch], over Bluetooth ([byBluetooth], ADR 0068) or NFC (dev builds). */
internal fun touchWords(touch: TouchState, byBluetooth: Boolean): TouchWords = when (touch) {
    TouchState.READY -> if (byBluetooth) {
        TouchWords(
            "Hold the phones together",
            "firl uses Bluetooth here: both open Meet someone, hold the phones close and keep still until both phones ask. Bluetooth can't tell who is there, so compare all four emoji before you confirm.",
            "Bluetooth is on",
        )
    } else {
        TouchWords(
            "Touch phones to meet",
            "Both open Meet someone. Hold the phones back to back and keep still until both phones ask.",
            "NFC is on",
        )
    }
    TouchState.NEEDS_PERMISSION ->
        TouchWords("Allow Bluetooth", "firl needs Bluetooth to meet here. Allow it when Android asks, then tap Start touch.")
    // Only in release builds: dev builds show the codes instead.
    TouchState.MISSING -> if (byBluetooth) {
        TouchWords("This phone has no Bluetooth", "firl uses Bluetooth to meet people: it can't meet anyone on this phone.")
    } else {
        TouchWords("This phone has no NFC", "Meeting needs two phones that can touch: firl can't meet people on this one.")
    }
    TouchState.SWITCHED_OFF -> if (byBluetooth) {
        TouchWords("Bluetooth is off", "Switch it on in the phone's settings to meet by holding phones together.")
    } else {
        TouchWords("NFC is off", "Switch it on in the phone's settings to meet by touching phones.")
    }
}

/**
 * The toggle chip's words on a phone that can choose (ADR 0068 point 2):
 * what listens now, or nothing; the chip and its Bluetooth switch are shown
 * in every state, so the person can always switch back.
 */
internal fun carrierChip(touch: TouchState, byBluetooth: Boolean): String? = touchWords(touch, byBluetooth).chip

/** Touch phones and confirm. Codes (QR or pasted) are one tap away, or shown when there is no Bluetooth; dev builds only. */
@Composable
fun MeetScreen(model: MeetViewModel, scanner: QrScanner, phoneTouch: PhoneTouch, onDone: () -> Unit) {
    // At once, not a moment later: a letter typed in between would be lost.
    val ui by model.ui.collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)
    // Paused: not called, so nothing listens or advertises (ADR 0068 point 14).
    val touch = if (ui.paused) {
        TouchState.READY
    } else {
        phoneTouch.rememberTouch(ui.touchAttempt, model::codeForTouch, model::touched, model::touchFailed)
    }
    var codes by rememberSaveable { mutableStateOf(false) }
    val buzz = LocalHapticFeedback.current
    LaunchedEffect(ui.confirm, ui.met) {
        if (ui.confirm != null || ui.met != null) buzz.performHapticFeedback(HapticFeedbackType.LongPress)
    }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Meet someone", onBack = onDone)
        val asked = ui.confirm
        val other = ui.waitingFor ?: ui.met
        when {
            asked != null -> Confirm(asked, ui, model::confirm, model::notThem)
            other != null -> Finish(other, ui, onDone)
            ui.byCode && (codes || touch == TouchState.MISSING) -> Codes(
                model, scanner, onDone,
                onTouch = { codes = false }.takeIf { touch != TouchState.MISSING },
            )
            else -> Touch(
                ui, touch, phoneTouch.byBluetooth, model::startTouch,
                onCodes = { codes = true }.takeIf { ui.byCode },
                onDone,
                // A fresh attempt on the other carrier: the old one stops first.
                onSwitch = { on: Boolean -> phoneTouch.choose(on); model.startTouch() }.takeIf { phoneTouch.canChoose },
            )
        }
    }
}

@Composable
internal fun Touch(
    ui: MeetState,
    touch: TouchState,
    byBluetooth: Boolean,
    onStart: () -> Unit,
    onCodes: (() -> Unit)?,
    onDone: () -> Unit,
    onSwitch: ((Boolean) -> Unit)? = null,
) = Step(
    ui.step,
    content = {
        TouchPicture(Modifier.fillMaxWidth().height(210.dp))
        val words = if (ui.paused) PAUSED else touchWords(touch, byBluetooth)
        Title(words.title)
        Explain(words.explain)
        if (onSwitch != null) {
            ToggleChip(words.chip, FirlIcons.Touch, "Bluetooth", byBluetooth, onSwitch)
        } else {
            words.chip?.let { StatusChip(it, FirlIcons.Touch) }
        }
        ui.status?.let { Text(it, style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center) }
        ui.secondsLeft?.let { TimeLeft(it) }
        ProblemText(ui.problem)
    },
    end = {
        NoteCard(
            "The touch only swaps a short code. The rest goes over the internet, end-to-end encrypted: " +
                "both phones then show the same emoji, and nothing is saved until you both confirm.",
            FirlIcons.Online,
        )
        // It already listens while this screen is shown: this starts it again
        // by hand, e.g. when a touch did nothing.
        if (touch == TouchState.READY || touch == TouchState.NEEDS_PERMISSION) WideButton("Start touch", onStart, icon = FirlIcons.Touch)
        WideOutlinedButton("Done", onDone)
        // Dev builds only (ADR 0070): release builds meet by touch alone.
        if (onCodes != null) {
            TextButton(onCodes, Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
                Icon(FirlIcons.Code, contentDescription = null, Modifier.padding(end = 8.dp).size(20.dp))
                Text("Use a code instead")
            }
        }
    },
)

@Composable
internal fun Confirm(asked: Person, ui: MeetState, onConfirm: () -> Unit, onNotThem: () -> Unit) = Step(
    ui.step,
    content = {
        val emoji = ui.meeting?.emoji.orEmpty()
        if (emoji.isEmpty()) {
            Box(
                Modifier.padding(top = 48.dp).size(88.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                val tint = MaterialTheme.colorScheme.onPrimaryContainer
                Icon(FirlIcons.Touch, contentDescription = null, Modifier.size(40.dp), tint = tint)
            }
        } else {
            EmojiRow(emoji)
        }
        if (emoji.isNotEmpty()) {
            // Their name and photo, as their phone sent them (ADR 0065).
            Avatar(asked.name, Modifier.padding(top = 16.dp), size = 96.dp, photo = ui.meeting?.photo?.jpeg)
        }
        Title("Is this ${asked.name}?")
        if (emoji.isNotEmpty()) {
            Explain(
                "Both phones must show these ${emoji.size} emoji, in this order. If they differ, " +
                    "tap Not them: someone may be in between.",
            )
        }
        // Always the name from their key: the other phone can only show that.
        Explain("Their phone must say it is ${asked.firstName}. On this one, you are ${ui.myName}.")
        ui.secondsLeft?.let { TimeLeft(it) }
        ProblemText(ui.problem)
    },
    end = {
        WideButton("Confirm", onConfirm, icon = FirlIcons.Check)
        WideOutlinedButton("Not them", onNotThem, color = MaterialTheme.colorScheme.error)
    },
)

/** The emoji to compare: big, with their names below (also read out by screen readers). */
@Composable
private fun EmojiRow(emoji: List<Emoji>) = Row(
    Modifier.fillMaxWidth().padding(top = 24.dp),
    horizontalArrangement = Arrangement.SpaceEvenly,
) {
    for (e in emoji) {
        Column(
            Modifier.semantics(mergeDescendants = true) { },
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text(e.symbol, style = MaterialTheme.typography.displayMedium)
            Text(e.name, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** This side confirmed: what is done, and what the other person still has to do. */
@Composable
internal fun Finish(other: Person, ui: MeetState, onDone: () -> Unit) {
    val name = other.name
    val met = ui.met != null
    Step(
        ui.step,
        content = {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Avatar(name, size = 56.dp, personId = other.id, photo = ui.meeting?.photo?.jpeg)
                Column {
                    Text(
                        if (met) "Met $name" else "Waiting for $name",
                        style = MaterialTheme.typography.titleLarge,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    )
                    Text(
                        if (met) "You can chat now." else "You confirmed. They still have to.",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(18.dp)) {
                Stage(Progress.DONE, "Phones touched", "The same emoji on both phones")
                Stage(Progress.DONE, "You confirmed", "Your phone signed: you met $name")
                Stage(
                    if (met) Progress.DONE else Progress.NOW,
                    if (met) "They confirmed" else "They confirm",
                    "Whoever confirms second finishes it for both",
                )
                Stage(
                    if (met) Progress.DONE else Progress.LATER,
                    "Contact added",
                    "Finished over the internet, end-to-end encrypted",
                )
            }
            ui.secondsLeft?.let { TimeLeft(it) }
        },
        end = {
            if (!met) {
                NoteCard(
                    "Both phones need internet to finish. If they say Not them, nothing is kept.",
                    FirlIcons.Online,
                )
            }
            if (met) WideButton("Done", onDone) else WideOutlinedButton("Done", onDone)
        },
    )
}

private enum class Progress { DONE, NOW, LATER }

@Composable
private fun Stage(progress: Progress, title: String, detail: String) {
    val scheme = MaterialTheme.colorScheme
    Row(Modifier.semantics(mergeDescendants = true) { }, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        when (progress) {
            Progress.DONE -> Box(
                Modifier.size(28.dp).background(scheme.primary, CircleShape),
                contentAlignment = Alignment.Center,
            ) { Icon(FirlIcons.Check, contentDescription = "Done", Modifier.size(16.dp), tint = scheme.onPrimary) }
            Progress.NOW -> CircularProgressIndicator(
                Modifier.size(28.dp),
                strokeWidth = 3.dp,
                trackColor = scheme.primaryContainer,
            )
            Progress.LATER -> Box(Modifier.size(28.dp).border(2.dp, scheme.outlineVariant, CircleShape))
        }
        Column(Modifier.padding(top = 3.dp)) {
            val color = if (progress == Progress.LATER) scheme.onSurfaceVariant else scheme.onBackground
            Text(title, style = MaterialTheme.typography.titleSmall, color = color)
            Text(detail, style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
        }
    }
}

/** One step of meeting by touch: [end] stays at the bottom, and it scrolls where it doesn't fit. */
@Composable
private fun Step(
    step: MeetStep,
    content: @Composable ColumnScope.() -> Unit,
    end: @Composable ColumnScope.() -> Unit,
) = BoxWithConstraints(Modifier.fillMaxSize()) {
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = maxHeight)
            .padding(start = 24.dp, end = 24.dp, top = 18.dp, bottom = 28.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(
            Modifier.padding(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Steps(listOf("Touch phones", "Confirm", "Finish online"), step.ordinal)
            content()
        }
        Column(verticalArrangement = Arrangement.spacedBy(12.dp), content = end)
    }
}

@Composable
private fun Title(text: String) = Text(
    text,
    style = MaterialTheme.typography.headlineMedium,
    textAlign = TextAlign.Center,
    modifier = Modifier.semantics { heading() },
)

@Composable
private fun Explain(text: String) =
    Text(text, textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
private fun TimeLeft(seconds: Int) = Text(
    "About $seconds s left",
    style = MaterialTheme.typography.bodySmall,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
)
