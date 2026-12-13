package dev.firl.bridge

import java.nio.file.Files
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import uniffi.firl_ffi.Event
import uniffi.firl_ffi.FirlNode

/** The real core on this computer: two phones meet and the Flow says so. */
class CoreEventsTest {
    private fun open(): FirlNode = runBlocking {
        val folder = Files.createTempDirectory("firl-bridge").toString()
        FirlNode.openDev(folder, null, false)
    }

    @Test
    fun aNewContactArrivesAsAnEvent() = runBlocking {
        val a = open()
        val b = open()
        a.reachDirectly(b.localAddress()!!)
        b.reachDirectly(a.localAddress()!!)
        val events = CoreEvents(a).also { it.start() }
        val added = async(start = CoroutineStart.UNDISPATCHED) {
            withTimeout(60_000) { events.events.filterIsInstance<Event.ContactAdded>().first() }
        }
        val codeA = a.meetCode()
        val codeB = b.meetCode()
        a.meet(codeB) // b hasn't taken a's code yet
        b.meet(codeA)
        assertEquals(b.me().id, added.await().contact.id)
        a.stop()
        b.stop()
    }
}
