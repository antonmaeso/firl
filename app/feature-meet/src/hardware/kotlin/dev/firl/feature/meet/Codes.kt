package dev.firl.feature.meet

import androidx.compose.runtime.Composable
import dev.firl.platform.QrScanner

/**
 * Release builds don't meet by code (ADR 0070): never shown, as their
 * `MeetState.byCode` is false. Empty, so no part of the dev screen (pasting,
 * copying, showing codes) is in a release APK.
 */
@Suppress("UNUSED_PARAMETER")
@Composable
internal fun Codes(
    model: MeetViewModel,
    scanner: QrScanner,
    onDone: () -> Unit,
    onTouch: (() -> Unit)?,
) = Unit
