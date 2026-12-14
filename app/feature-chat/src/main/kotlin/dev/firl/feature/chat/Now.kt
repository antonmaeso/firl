package dev.firl.feature.chat

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.LifecycleResumeEffect
import java.time.Duration
import java.time.ZonedDateTime
import kotlinx.coroutines.delay

/**
 * A time on the current day, for saying "today" and "yesterday". It changes
 * at midnight, and when the screen comes back on another day or in another
 * time zone.
 */
@Composable
internal fun rememberToday(): ZonedDateTime {
    var now by remember { mutableStateOf(ZonedDateTime.now()) }
    LifecycleResumeEffect(Unit) {
        now = newerDay(now, ZonedDateTime.now())
        onPauseOrDispose { }
    }
    LaunchedEffect(now) {
        delay(untilTomorrow(now).toMillis())
        now = ZonedDateTime.now()
    }
    return now
}

/** [now] if its day or time zone differs from [shown]'s, else [shown]: nothing to draw again. */
internal fun newerDay(shown: ZonedDateTime, now: ZonedDateTime): ZonedDateTime =
    if (now.toLocalDate() == shown.toLocalDate() && now.zone == shown.zone) shown else now

/** From [now] to just after the next midnight. */
internal fun untilTomorrow(now: ZonedDateTime): Duration =
    Duration.between(now, now.toLocalDate().plusDays(1).atStartOfDay(now.zone)).plusSeconds(1)
