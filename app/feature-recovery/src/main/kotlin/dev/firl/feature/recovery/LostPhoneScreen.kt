package dev.firl.feature.recovery

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.LostPhone

/**
 * "Lost your phone?" on a new phone (Three Amigos, ADR 0063): meet your
 * recovery friends; they vouch for you in person. [onMeet] opens meeting.
 */
@Composable
fun LostPhoneScreen(model: LostPhoneViewModel, onBack: () -> Unit, onMeet: () -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle()
    LaunchedEffect(model) { model.watch() }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Lost your phone?", onBack = onBack)
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val lost = ui.lost
            when {
                lost == null -> FirstFriend(onMeet)
                lost.done -> Done(lost)
                !ui.chosen -> Choose(ui, lost, model)
                else -> Vouching(lost, model, onMeet)
            }
            ProblemText(ui.problem)
        }
    }
}

@Composable
private fun FirstFriend(onMeet: () -> Unit) {
    Text(
        "Your recovery friends can bring you back: the people you chose to vouch for you.",
        style = MaterialTheme.typography.bodyLarge,
    )
    Text(
        "Meet one of them with this phone. On their phone they open you in People and say " +
            "\"Vouch: this is the new phone of…\", then choose your old name.",
        style = MaterialTheme.typography.bodyLarge,
    )
    WideButton("Meet a friend", onMeet)
    Quiet("Didn't choose recovery friends? Recover with your words and friends instead, if you set that up.")
}

@Composable
private fun Choose(ui: LostPhoneState, lost: LostPhone, model: LostPhoneViewModel) {
    Text(
        "Your friends: ${lost.needed} of them must vouch for you, in person. Tick those you'll meet.",
        style = MaterialTheme.typography.bodyLarge,
    )
    for (f in lost.friends) PersonTick(f, f.id in ui.ticked) { model.toggle(f.id) }
    val n = ui.ticked.size
    WideButton(if (n < lost.needed) "Tick ${lost.needed - n} more" else "These $n will vouch", { model.choose() })
}

@Composable
private fun Vouching(lost: LostPhone, model: LostPhoneViewModel, onMeet: () -> Unit) {
    Text("Meet each of them with this phone; they vouch as you meet.", style = MaterialTheme.typography.bodyLarge)
    for (f in lost.friends.filter { it.id in lost.vouchers }) {
        Text(
            (if (f.id in lost.signed) "✓ " else "… ") + f.name,
            style = MaterialTheme.typography.titleMedium,
        )
    }
    Quiet("${lost.signed.size} of ${lost.vouchers.size} vouched")
    WideButton("Meet a friend", onMeet)
    WideOutlinedButton("Ask again", { model.ask() })
}

@Composable
private fun Done(lost: LostPhone) {
    Text("Your friends vouched for you.", style = MaterialTheme.typography.headlineSmall)
    Text(
        "In two days your contacts find this phone, one by one as they come online, and your chats " +
            "follow. Old messages don't come back.",
        style = MaterialTheme.typography.bodyLarge,
    )
    Quiet("${lost.signed.size} friends vouched")
}

@Composable
private fun Quiet(text: String) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
