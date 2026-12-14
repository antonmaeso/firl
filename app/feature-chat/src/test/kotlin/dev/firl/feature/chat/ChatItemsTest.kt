package dev.firl.feature.chat

import dev.firl.domain.Chat
import dev.firl.domain.Message
import dev.firl.domain.Person
import java.time.ZoneOffset
import java.time.ZonedDateTime
import kotlin.test.assertEquals
import kotlin.test.assertNull
import org.junit.jupiter.api.Test

class ChatItemsTest {
    private val me = Person("aa", "me", true)
    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "Bo", false)
    private val now = ZonedDateTime.of(2026, 12, 14, 9, 0, 0, 0, ZoneOffset.UTC)

    private fun line(id: String, day: Int) = Message(id, ana, now.withDayOfMonth(day).toEpochSecond(), id)

    private fun shown(vararg messages: Message) = withDays(messages.toList(), now).map {
        when (it) {
            is ChatItem.Day -> "[${it.name}]"
            is ChatItem.Line -> it.message.id
        }
    }

    @Test
    fun eachDayHasOneHeading() {
        assertEquals(emptyList(), shown())
        assertEquals(
            listOf("[Yesterday]", "a", "b", "[Today]", "c"),
            shown(line("a", 13), line("b", 13), line("c", 14)),
        )
    }

    @Test
    fun aWrongClockChangesNoOrderAndNoKey() {
        val items = withDays(listOf(line("a", 14), line("b", 13), line("c", 14)), now)
        assertEquals(listOf("a", "b", "c"), items.filterIsInstance<ChatItem.Line>().map { it.message.id })
        assertEquals(items.size, items.map { it.key }.toSet().size, "two headings may say the same")
    }

    @Test
    fun theTitleIsntSaidTwice() {
        assertNull(whoIsIn(Chat("1", "Ana", listOf(me, ana), true)))
        assertEquals("Ana", whoIsIn(Chat("1", "climbing", listOf(me, ana), true)))
        assertEquals("You, Ana, Bo", whoIsIn(Chat("1", "climbing", listOf(me, ana, bo), true)))
        assertEquals("Ana, Bo", whoIsIn(Chat("1", "climbing", listOf(ana, bo), false)))
    }
}
