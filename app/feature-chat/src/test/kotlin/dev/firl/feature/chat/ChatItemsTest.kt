package dev.firl.feature.chat

import dev.firl.designsystem.BubbleTone
import dev.firl.domain.Chat
import dev.firl.domain.Delivery
import dev.firl.domain.Message
import dev.firl.domain.Note
import dev.firl.domain.Person
import dev.firl.domain.Unsent
import java.time.ZoneOffset
import java.time.ZonedDateTime
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.junit.jupiter.api.Test

class ChatItemsTest {
    private val me = Person("aa", "me", true)
    private val ana = Person("bb", "Ana", false)
    private val bo = Person("cc", "Bo", false)
    private val now = ZonedDateTime.of(2026, 12, 14, 9, 0, 0, 0, ZoneOffset.UTC)

    private fun line(id: String, day: Int) = Message(id, ana, now.withDayOfMonth(day).toEpochSecond(), id)

    private fun shown(vararg messages: Message) = chatItems(messages.toList(), now = now).map {
        when (it) {
            is ChatItem.Day -> "[${it.name}]"
            is ChatItem.Line -> it.message.id
            is ChatItem.Happened -> error("no notes here")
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
        val items = chatItems(listOf(line("a", 14), line("b", 13), line("c", 14)), now = now)
        assertEquals(listOf("a", "b", "c"), items.filterIsInstance<ChatItem.Line>().map { it.message.id })
        assertEquals(items.size, items.map { it.key }.toSet().size, "two headings may say the same")
    }

    @Test
    fun aNewDayChangesTheHeadings() {
        val later = now.plusHours(2)
        assertEquals(now, newerDay(now, later), "the same day: nothing to draw again")
        val tomorrow = now.plus(untilTomorrow(now))
        assertEquals(15, tomorrow.dayOfMonth)
        val shown = chatItems(listOf(line("a", 14)), now = newerDay(now, tomorrow))
        assertEquals("Yesterday", (shown.first() as ChatItem.Day).name)
    }

    @Test
    fun notesStandBetweenTheMessages() {
        fun note(id: String, place: Int, day: Int = 14) =
            Note(id, ana, now.withDayOfMonth(day).toEpochSecond(), Note.What.Started, place)
        val items = chatItems(
            listOf(line("a", 13), line("b", 14)),
            listOf(note("start", 0, day = 13), note("first", 1), note("second", 1), note("end", 2)),
            now,
        )
        assertEquals(
            listOf("day-start", "start", "a", "day-first", "first", "second", "b", "end"),
            items.map { it.key },
        )
        assertEquals(listOf("day-x", "x"), chatItems(emptyList(), listOf(note("x", 0)), now).map { it.key })
    }

    @Test
    fun notesAreSentences() {
        fun said(by: Person, what: Note.What) = inWords(Note("n", by, 1, what, 0))
        assertEquals("You started this chat", said(me, Note.What.Started))
        assertEquals("Ana added Bo, who can read from here on, not before", said(ana, Note.What.Added(bo)))
        assertEquals("Ana added you. Earlier messages stay locked", said(ana, Note.What.Added(me)))
        assertEquals("Bo left", said(bo, Note.What.Left(bo)))
        assertEquals("You left", said(me, Note.What.Left(me)))
    }

    @Test
    fun deliverySaysWhoHasItNotWhoReadIt() {
        fun said(reached: Int, members: Int) = delivered(Message("m", me, 1, "hi", Delivery(reached, members)))
        assertEquals("Not delivered yet", said(0, 2))
        assertEquals("Delivered to 1 of 2", said(1, 2))
        assertEquals("Delivered", said(2, 2))
        assertNull(said(0, 0), "everyone left")
        assertNull(delivered(line("a", 14)), "someone else's")
    }

    @Test
    fun unsentMessagesSaySo() {
        assertEquals("Waiting to send", delivered(Message("unsent-1", me, 1, "hi", unsent = Unsent.QUEUED)))
        assertEquals("Not sent", delivered(Message("unsent-1", me, 1, "hi", unsent = Unsent.REFUSED)))
    }

    @Test
    fun ownMessagesAreGoldUntilAPhoneHasThem() {
        fun tone(reached: Int, members: Int) = toneOf(Message("m", me, 1, "hi", Delivery(reached, members)))
        assertEquals(BubbleTone.WAITING, toneOf(Message("unsent-1", me, 1, "hi", unsent = Unsent.QUEUED)))
        assertEquals(BubbleTone.NOT_SENT, toneOf(Message("unsent-1", me, 1, "hi", unsent = Unsent.REFUSED)))
        assertEquals(BubbleTone.WAITING, tone(0, 2))
        assertEquals(BubbleTone.PARTLY, tone(1, 2))
        assertEquals(BubbleTone.PLAIN, tone(2, 2))
        assertEquals(BubbleTone.PLAIN, tone(0, 0), "everyone left: nothing to wait for")
        assertEquals(BubbleTone.PLAIN, toneOf(line("a", 14)), "someone else's")
    }

    @Test
    fun tappingAMessageSaysWhoHasIt() {
        val sent = Message("m", me, 1, "hi", Delivery(1, 2, listOf(ana), listOf(bo)))
        val r = receiptOf(sent)!!
        assertEquals(listOf(ana.name) to listOf(bo.name), r.have to r.waiting)
        assertEquals(false, r.removable, "it left the phone")
        val queued = receiptOf(Message("unsent-1", me, 1, "hi", unsent = Unsent.QUEUED))!!
        assertEquals(true, queued.removable)
        assertEquals(emptyList(), queued.have)
        assertNull(receiptOf(line("a", 14)), "someone else's")
    }

    /** ADR 0043: a friend's phone keeps it until they're back. */
    @Test
    fun aMessageWaitingWithAFriendSaysSo() {
        fun mine(d: Delivery) = Message("m", me, 1, "hi", d)
        val all = mine(Delivery(0, 1, waiting = listOf(ana), withFriend = listOf(ana)))
        assertEquals("Waiting with a friend", delivered(all))
        assertEquals(BubbleTone.PARTLY, toneOf(all), "safe, but not there yet")
        val some = mine(Delivery(0, 2, waiting = listOf(ana, bo), withFriend = listOf(ana)))
        assertEquals("Waiting with a friend for 1 of 2", delivered(some))
        assertEquals(BubbleTone.WAITING, toneOf(some))
        val rest = mine(Delivery(1, 2, have = listOf(bo), waiting = listOf(ana), withFriend = listOf(ana)))
        assertEquals("Delivered to 1 of 2, 1 with a friend", delivered(rest))
        assertEquals("Delivered", delivered(mine(Delivery(1, 1, have = listOf(ana)))))
        val r = receiptOf(some)!!
        assertEquals(listOf(bo.name) to listOf(ana.name), r.waiting to r.withFriend)
        assertTrue("can't read it" in r.note.orEmpty())
    }

    @Test
    fun theTitleIsntSaidTwice() {
        assertNull(whoIsIn(Chat("1", "Ana", listOf(me, ana), true)))
        assertEquals("Ana", whoIsIn(Chat("1", "climbing", listOf(me, ana), true)))
        assertEquals("You, Ana, Bo", whoIsIn(Chat("1", "climbing", listOf(me, ana, bo), true)))
        assertEquals("Ana, Bo", whoIsIn(Chat("1", "climbing", listOf(ana, bo), false)))
    }
}
