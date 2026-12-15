import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.jupiter.api.Assumptions.assumeTrue
import uniffi.firl_ffi.Chat
import uniffi.firl_ffi.Event
import uniffi.firl_ffi.EventListener
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.FirlNode
import uniffi.firl_ffi.MeetingState
import uniffi.firl_ffi.Person
import java.nio.file.Files
import java.nio.file.Path
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** A phone, with its events in a channel (the app will use a Flow). */
class Phone(val node: FirlNode, val folder: Path) {
    val events = Channel<Event>(Channel.UNLIMITED)

    init {
        node.start(object : EventListener {
            override fun onEvent(event: Event) {
                events.trySend(event)
            }
        })
    }

    /** The next event of type [E]; others before it are skipped. */
    suspend inline fun <reified E : Event> next(): E = withTimeout(120_000) {
        var event = events.receive()
        while (event !is E) event = events.receive()
        event
    }

    suspend fun close() {
        node.stop()
        node.close()
    }
}

suspend fun open(relay: String? = null, folder: Path = Files.createTempDirectory("firl-kotlin")): Phone =
    Phone(FirlNode.openDev(folder.toString(), relay, relay != null), folder)

fun connect(a: Phone, b: Phone) {
    a.node.reachDirectly(assertNotNull(b.node.localAddress()))
    b.node.reachDirectly(assertNotNull(a.node.localAddress()))
}

suspend fun meet(a: Phone, b: Phone): Person {
    val codeA = a.node.meetCode()
    val codeB = b.node.meetCode()
    assertNull(a.node.meet(codeB), "b hasn't taken a's code yet")
    assertNotNull(b.node.meet(codeA))
    return a.next<Event.ContactAdded>().contact
}

class TwoPhonesTest {
    private suspend fun chatBothWays(a: Phone, b: Phone): Chat {
        val bob = meet(a, b)
        assertEquals(b.node.me().id, bob.id)
        val chat = a.node.createChat("pals", listOf(bob.id))
        assertEquals(chat.id, b.next<Event.ChatAdded>().chat.id)

        a.node.send(chat.id, "hello bob 🦀")
        val hello = b.next<Event.MessageReceived>()
        assertEquals("hello bob 🦀", hello.message.text)
        assertEquals(a.node.me().id, hello.message.author.id)
        b.node.send(chat.id, "¿qué tal?")
        assertEquals("¿qué tal?", a.next<Event.MessageReceived>().message.text)

        assertEquals(a.node.messages(chat.id).map { it.id }, b.node.messages(chat.id).map { it.id })
        return chat
    }

    /** Roadmap 2.3: meeting by touch from Kotlin, the touches handed over by hand (ADR 0045). */
    @Test fun meetByTouch() = runBlocking {
        val a = open()
        val b = open()
        connect(a, b)
        val ta = a.node.touchOffer()
        val tb = b.node.touchOffer()
        val dialed = listOf(a.node.touched(tb), b.node.touched(ta))
        assertEquals(1, dialed.count { it != null }, "exactly one dials")
        (if (dialed[0] == null) a else b).next<Event.MeetingChanged>()
        val ma = assertNotNull(a.node.meeting())
        val mb = assertNotNull(b.node.meeting())
        assertEquals(4, ma.emoji.size)
        assertEquals(ma.emoji, mb.emoji, "both screens show the same emoji")
        assertEquals(MeetingState.COMPARING, ma.state)
        assertEquals(b.node.me().id, ma.person.id)
        assertFailsWith<FirlException.MeetingFailed> { a.node.touchOffer() }
        assertNull(a.node.confirmMeeting(), "b hasn't confirmed yet")
        assertEquals(a.node.me().id, assertNotNull(b.node.confirmMeeting()).id)
        assertEquals(b.node.me().id, a.next<Event.ContactAdded>().contact.id)
        assertEquals(MeetingState.MET, a.node.meeting()?.state)
        a.close()
        b.close()
    }

    @Test fun meetChatAndReopen() = runBlocking {
        val a = open()
        var b = open()
        connect(a, b)
        val chat = chatBothWays(a, b)

        b.close()
        a.node.send(chat.id, "while you were out")
        b = open(folder = b.folder)
        connect(a, b)
        assertEquals("while you were out", b.next<Event.MessageReceived>().message.text)
        assertEquals(3, b.node.messages(chat.id).size)
        a.close()
        b.close()
    }

    /** An app bug in the listener loses that event only. */
    @Test fun aThrowingListenerKeepsGettingEvents() = runBlocking {
        val a = open()
        val b = open()
        connect(a, b)
        val later = Channel<Event>(Channel.UNLIMITED)
        a.node.start(object : EventListener {
            override fun onEvent(event: Event) {
                if (event is Event.ContactAdded) error("a bug in the app")
                later.trySend(event)
            }
        })
        val codeA = a.node.meetCode()
        a.node.meet(b.node.meetCode())
        val alice = assertNotNull(b.node.meet(codeA))
        while (a.node.contacts().isEmpty()) kotlinx.coroutines.delay(100)
        kotlinx.coroutines.delay(1_500)
        val chat = b.node.createChat("pals", listOf(alice.id))
        val added = withTimeout(120_000) { later.receive() }
        assertEquals(chat.id, (added as Event.ChatAdded).chat.id)
        a.close()
        b.close()
    }

    /** The same through a real relay: set FIRL_TEST_RELAY=http://... */
    @Test fun chatThroughARelay() = runBlocking {
        val relay = System.getenv("FIRL_TEST_RELAY")
        assumeTrue(!relay.isNullOrEmpty(), "no FIRL_TEST_RELAY")
        val a = open(relay)
        val b = open(relay)
        kotlinx.coroutines.delay(3_000) // both reach the relay
        chatBothWays(a, b)
        a.close()
        b.close()
    }

    @Test fun errorsBecomeExceptions() = runBlocking {
        val a = open()
        assertFailsWith<FirlException.NotFound> { a.node.messages("nope") }
        assertFailsWith<FirlException.NotFound> { a.node.send("nope", "x") }
        a.node.meetCode()
        val e = assertFailsWith<FirlException.MeetingFailed> { a.node.meet("not a code") }
        assertTrue("not a meeting code" in e.reason)
        assertFailsWith<FirlException.CannotStart> { FirlNode.openDev("/dev/null/x", null, false) }
        a.close()
    }
}
