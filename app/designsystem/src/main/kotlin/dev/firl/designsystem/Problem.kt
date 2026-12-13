package dev.firl.designsystem

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier

/** A short error line, or nothing. */
@Composable
fun ProblemText(problem: String?, modifier: Modifier = Modifier) {
    if (problem != null) Text(problem, modifier = modifier, color = MaterialTheme.colorScheme.error)
}
