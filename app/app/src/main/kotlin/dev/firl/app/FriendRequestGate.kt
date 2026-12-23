package dev.firl.app

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import dev.firl.domain.ShareKind
import dev.firl.feature.recovery.FriendApprovalViewModel
import dev.firl.feature.recovery.FriendRequestScreen

/**
 * A friend's screen for a recovery request, over every screen while one is waiting (ADR 0069).
 * The person approves with this phone's unlock; the answer goes back to the asker. Nothing shows
 * until the phone is open (the port is set on open).
 */
@Composable
fun FriendRequestGate(holder: WordsRecoveryPort, route: String?) {
    val port = holder.port ?: return
    val vm = remember(port) { FriendApprovalViewModel(port) }
    val ui by vm.ui.collectAsState()
    // Requests come over the network, with no event: look while the app is on screen.
    WhileShown(port, route) { vm.refresh() }
    val first = ui.requests.firstOrNull() ?: return
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        FriendRequestScreen(
            askerName = first.request.askerName,
            waiting = first.waiting,
            outcome = first.outcome ?: ui.problem,
            tooOld = ui.tooOld,
            enrolling = first.request.kind == ShareKind.ENROL,
            onApprove = { vm.help(first.request.id) },
            onNotNow = { vm.decline(first.request.id) },
        )
    }
}
