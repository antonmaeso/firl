import kotlinx.coroutines.runBlocking
import uniffi.firl_ffi.Event
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.FirlNode
import uniffi.firl_ffi.HardwareKey
import uniffi.firl_ffi.KeyException
import uniffi.firl_ffi.KeyLevel
import java.math.BigInteger
import java.nio.file.Files
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * The app's hardware key as the JVM makes one: P-256, `SHA256withECDSA`,
 * DER signatures, exactly the shape the Android Keystore gives (ADR 0060).
 * [locked] makes it refuse as a key whose unlock window ran out.
 */
class JvmKey : HardwareKey {
    private val pair = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }.generateKeyPair()

    @Volatile var locked = false

    override fun publicKey(): ByteArray {
        val w = (pair.public as ECPublicKey).w
        fun fixed(n: BigInteger) = n.toByteArray().takeLast(32).toByteArray().let { ByteArray(32 - it.size) + it }
        return byteArrayOf(4) + fixed(w.affineX) + fixed(w.affineY)
    }

    override fun attestationChain(): List<ByteArray> = emptyList()

    override fun sign(message: ByteArray): ByteArray {
        if (locked) throw KeyException.NeedsAuth()
        return Signature.getInstance("SHA256withECDSA").run {
            initSign(pair.private)
            update(message)
            sign()
        }
    }
}

class HardwareKeyTest {
    /** ADR 0060: a phone opened with a key Kotlin holds meets by touch; a locked key is asked again after unlocking. */
    @Test fun aKotlinKeyMeetsAndALockedOneWaits() = runBlocking {
        val key = JvmKey()
        val folder = Files.createTempDirectory("firl-hw")
        val a = Phone(FirlNode.open(folder.toString(), key, ByteArray(32) { 9 }, null, false), folder)
        val protection = a.node.keyProtection()
        assertFalse(protection.attested)
        assertFalse(protection.software)
        assertEquals(KeyLevel.UNPROVEN, protection.level)
        assertEquals("no attestation", protection.problem)
        val b = open()
        connect(a, b)
        val ta = a.node.touchOffer()
        val tb = b.node.touchOffer()
        val dialed = listOf(a.node.touched(tb), b.node.touched(ta))
        (if (dialed[0] == null) a else b).next<Event.MeetingChanged>()
        key.locked = true
        val e = assertFailsWith<FirlException.MeetingFailed> { a.node.confirmMeeting() }
        assertTrue(e.reason.contains("unlock"), e.reason)
        key.locked = false
        assertNull(a.node.confirmMeeting())
        assertEquals(a.node.me().id, assertNotNull(b.node.confirmMeeting()).id)
        a.close()
        b.close()
    }

    @Test fun aShortStorageKeyCannotStart() = runBlocking {
        val folder = Files.createTempDirectory("firl-hw")
        assertFailsWith<FirlException.CannotStart> { FirlNode.open(folder.toString(), JvmKey(), ByteArray(16), null, false) }
        Unit
    }
}
