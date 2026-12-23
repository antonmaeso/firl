package dev.firl.app

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.WordsShape

/** The three-phone test's shape: both friends are needed. Only the dev core accepts it. */
private val TWO_FRIENDS = WordsShape(friendsChosen = 2, wordCount = WordsShape.DEFAULT.wordCount)

/** Dev builds only (scripts/check-release-apk.sh looks for this text): a setup with two friends. */
@Composable
internal fun TestShapes(onPick: (WordsShape) -> Unit) {
    WideOutlinedButton("Test with 2 friends", onClick = { onPick(TWO_FRIENDS) }, modifier = Modifier.fillMaxWidth())
    Text(
        "For testing with three phones: both friends are needed to recover. A real setup has 3 to 5 friends.",
        color = MaterialTheme.colorScheme.onBackground,
        modifier = Modifier.padding(top = 8.dp),
    )
}
