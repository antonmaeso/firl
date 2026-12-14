package dev.firl.designsystem

import java.time.Instant
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.temporal.ChronoUnit
import java.util.Locale

/**
 * When something happened, as short as it can be said at [now]: the time
 * today, "Yesterday", the weekday within a week, or the date.
 */
fun shortWhen(atSecs: Long, now: ZonedDateTime = ZonedDateTime.now(), locale: Locale = Locale.getDefault()): String {
    val at = Instant.ofEpochSecond(atSecs).atZone(now.zone)
    val pattern = when (ChronoUnit.DAYS.between(at.toLocalDate(), now.toLocalDate())) {
        0L -> return timeOf(atSecs, now, locale)
        1L -> return "Yesterday"
        in 2L..6L -> "EEE"
        else -> if (at.year == now.year) "d MMM" else "d MMM yyyy"
    }
    return DateTimeFormatter.ofPattern(pattern, locale).format(at)
}

/** The day something happened, as a heading at [now]: "Today", "Yesterday", or the date. */
fun dayOf(atSecs: Long, now: ZonedDateTime = ZonedDateTime.now(), locale: Locale = Locale.getDefault()): String {
    val at = Instant.ofEpochSecond(atSecs).atZone(now.zone)
    return when (ChronoUnit.DAYS.between(at.toLocalDate(), now.toLocalDate())) {
        0L -> "Today"
        1L -> "Yesterday"
        else -> DateTimeFormatter.ofPattern(if (at.year == now.year) "EEE d MMM" else "d MMM yyyy", locale).format(at)
    }
}

/** The time of day, in [now]'s time zone, the way [locale] writes it. */
fun timeOf(atSecs: Long, now: ZonedDateTime = ZonedDateTime.now(), locale: Locale = Locale.getDefault()): String =
    DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale)
        .format(Instant.ofEpochSecond(atSecs).atZone(now.zone))
