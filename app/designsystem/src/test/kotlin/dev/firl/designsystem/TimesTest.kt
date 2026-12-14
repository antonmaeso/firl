package dev.firl.designsystem

import java.time.ZoneId
import java.time.ZonedDateTime
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test

class TimesTest {
    private val zone = ZoneId.of("Europe/London")
    private val now = ZonedDateTime.of(2026, 12, 14, 9, 30, 0, 0, zone)

    private fun at(year: Int, month: Int, day: Int, hour: Int, minute: Int) =
        shortWhen(ZonedDateTime.of(year, month, day, hour, minute, 0, 0, zone).toEpochSecond(), now, Locale.UK)

    @Test
    fun theDayDecidesNotTheHours() {
        assertEquals("08:05", at(2026, 12, 14, 8, 5))
        assertEquals("00:00", at(2026, 12, 14, 0, 0))
        assertEquals("Yesterday", at(2026, 12, 13, 23, 59))
        assertEquals("Sat", at(2026, 12, 12, 10, 0))
        assertEquals("Tue", at(2026, 12, 8, 10, 0))
        assertEquals("7 Dec", at(2026, 12, 7, 10, 0))
        assertEquals("30 Dec 2025", at(2025, 12, 30, 10, 0))
    }

    @Test
    fun aDayIsAHeading() {
        fun day(year: Int, month: Int, day: Int) =
            dayOf(ZonedDateTime.of(year, month, day, 23, 59, 0, 0, zone).toEpochSecond(), now, Locale.UK)
        assertEquals("Today", day(2026, 12, 14))
        assertEquals("Yesterday", day(2026, 12, 13))
        assertEquals("Sat 12 Dec", day(2026, 12, 12))
        assertEquals("30 Dec 2025", day(2025, 12, 30))
    }

    @Test
    fun aClockThatRunsAheadShowsADate() = assertEquals("16 Dec", at(2026, 12, 16, 8, 0))
}
