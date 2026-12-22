package dev.firl.app

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import dev.firl.feature.recovery.OldPhoneCancelScreen
import dev.firl.feature.recovery.OldPhoneViewModel

/**
 * The old phone's warning, over every screen while a move to a new phone is waiting
 * (words move, ADR 0069). It reads the core's pending move again each time the route changes.
 * Nothing shows until the phone is open (the port is set on open).
 */
@Composable
fun OldPhoneWarningGate(holder: WordsRecoveryPort, route: String?) {
    val port = holder.port ?: return
    val vm = remember(port) { OldPhoneViewModel(port) }
    val ui by vm.ui.collectAsState()
    LaunchedEffect(route) { vm.refresh() }
    if (ui.move == null) return
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        OldPhoneCancelScreen(
            timeLeft = ui.timeLeft(now = System.currentTimeMillis() / 1000),
            busy = ui.busy,
            problem = ui.problem,
            onCancel = { vm.cancel() },
            onLetGoThrough = { vm.keep() },
        )
    }
}
