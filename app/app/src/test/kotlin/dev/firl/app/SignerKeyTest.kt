package dev.firl.app

import dev.firl.platform.DeviceSigner
import dev.firl.platform.KeyProtectionLevel
import dev.firl.platform.SignerException
import kotlin.test.assertContentEquals
import kotlin.test.assertFailsWith
import org.junit.jupiter.api.Test
import uniffi.firl_ffi.KeyException

class SignerKeyTest {
    private class Fake(var fail: SignerException.Reason? = null) : DeviceSigner {
        override val publicKey = byteArrayOf(4, 1, 2)
        override val attestationChain = listOf(byteArrayOf(0x30))
        override val protection = KeyProtectionLevel.STRONGBOX
        override fun sign(message: ByteArray): ByteArray {
            fail?.let { throw SignerException(it) }
            return message.reversedArray()
        }
    }

    @Test
    fun passesTheKeyAndSignaturesThrough() {
        val key = SignerKey(Fake())
        assertContentEquals(byteArrayOf(4, 1, 2), key.publicKey())
        assertContentEquals(byteArrayOf(0x30), key.attestationChain().single())
        assertContentEquals(byteArrayOf(2, 1), key.sign(byteArrayOf(1, 2)))
    }

    @Test
    fun eachRefusalBecomesTheCoresOwn() {
        val fake = Fake()
        val key = SignerKey(fake)
        fake.fail = SignerException.Reason.NEEDS_AUTH
        assertFailsWith<KeyException.NeedsAuth> { key.sign(byteArrayOf()) }
        fake.fail = SignerException.Reason.CANCELLED
        assertFailsWith<KeyException.Cancelled> { key.sign(byteArrayOf()) }
        fake.fail = SignerException.Reason.KEY_INVALIDATED
        assertFailsWith<KeyException.KeyInvalidated> { key.sign(byteArrayOf()) }
        fake.fail = SignerException.Reason.UNAVAILABLE
        assertFailsWith<KeyException.Unavailable> { key.sign(byteArrayOf()) }
    }
}
