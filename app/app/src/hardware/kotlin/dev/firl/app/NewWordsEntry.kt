package dev.firl.app

import androidx.compose.runtime.Composable
import dev.firl.domain.WordsRecovery

/** Release builds keep the 24-word entries until the words-and-friends setup is verified on phones (ADR 0069). */
internal const val NEW_WORDS_IN_BUILD = false

@Composable
fun NewWordsEntry(recovery: WordsRecovery?, onBack: () -> Unit, onMeet: () -> Unit) {
    // Not used in this build: NEW_WORDS_IN_BUILD is false.
}
