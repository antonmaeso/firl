package dev.firl.app

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.WideOutlinedButton

/** Release builds have no real recovery route either (dev only, ADR 0069). */
@Composable
@Suppress("UNUSED_PARAMETER")
fun RealRecovery(port: dev.firl.domain.WordsRecovery?, onBack: () -> Unit, onMeet: () -> Unit) {
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Recovery", onBack = onBack)
        Column(Modifier.padding(24.dp)) {
            Text("The real recovery route is not in this build.")
            WideOutlinedButton("Back", onClick = onBack, modifier = Modifier)
        }
    }
}

/** Release builds have no recovery demo: it is compiled out (dev only, with the fake). */
@Composable
fun RecoveryDemo(onBack: () -> Unit) {
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Recovery", onBack = onBack)
        Column(Modifier.padding(24.dp)) {
            Text("The recovery demo is not in this build.")
            WideOutlinedButton("Back", onClick = onBack, modifier = Modifier)
        }
    }
}
