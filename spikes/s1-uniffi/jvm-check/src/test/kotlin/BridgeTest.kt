import kotlinx.coroutines.runBlocking
import uniffi.firl_spike.Counter
import uniffi.firl_spike.NameException
import uniffi.firl_spike.checkedName
import uniffi.firl_spike.hello
import uniffi.firl_spike.slowHello
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertTrue

class BridgeTest {
    @Test fun plainCall() {
        assertTrue(hello("Sam").contains("Sam"))
    }

    @Test fun asyncCall() = runBlocking {
        val start = System.nanoTime()
        assertTrue(slowHello("Sam", 50u).contains("50 ms"))
        assertTrue((System.nanoTime() - start) / 1_000_000 >= 50)
    }

    @Test fun errorsBecomeExceptions() {
        assertFailsWith<NameException.Empty> { checkedName("") }
        val e = assertFailsWith<NameException.TooLong> { checkedName("x".repeat(40)) }
        assertEquals(40u, e.len)
        assertEquals("Sam", checkedName("Sam"))
    }

    @Test fun objectsKeepState() {
        Counter().use { c ->
            assertEquals(1uL, c.increment())
            assertEquals(2uL, c.increment())
        }
    }
}
