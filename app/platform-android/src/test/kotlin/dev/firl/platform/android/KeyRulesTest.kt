package dev.firl.platform.android

import dev.firl.platform.KeyProtectionLevel
import dev.firl.platform.UnsupportedPhoneException
import java.math.BigInteger
import kotlinx.coroutines.async
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.jupiter.api.Test

class KeyRulesTest {
    /** 🔒 Release builds refuse software keys and phones without a screen lock; dev builds allow both. */
    @Test
    fun releaseRefusesSoftwareKeysAndDevAllowsThem() {
        val release = KeyPolicy.RELEASE
        assertFailsWith<UnsupportedPhoneException> { release.check(KeyProtectionLevel.SOFTWARE) }
        release.check(KeyProtectionLevel.TRUSTED_ENVIRONMENT)
        release.check(KeyProtectionLevel.STRONGBOX)
        assertFailsWith<UnsupportedPhoneException> { release.checkScreenLock(false) }
        release.checkScreenLock(true)
        assertTrue(release.requireUserAuth)
        assertEquals(300, release.unlockWindowSeconds)

        val emulator = KeyPolicy.dev(phoneHasScreenLock = false)
        emulator.check(KeyProtectionLevel.SOFTWARE)
        emulator.checkScreenLock(false)
        assertFalse(emulator.requireUserAuth)
        assertTrue(KeyPolicy.dev(phoneHasScreenLock = true).requireUserAuth)
    }

    @Test
    fun theChallengeIsTheCoresOwn() {
        assertEquals("firl/identity/1", String(ATTESTATION_CHALLENGE, Charsets.US_ASCII))
    }

    @Test
    fun pointsBecomeSixtyFiveBytes() {
        val small = sec1Uncompressed(BigInteger.ONE, BigInteger.TWO)
        assertEquals(65, small.size)
        assertEquals(4, small[0].toInt())
        assertEquals(1, small[32].toInt())
        assertEquals(2, small[64].toInt())
        // A coordinate with its top bit set has a sign byte in Java: dropped.
        val big = BigInteger("ff" + "00".repeat(31), 16)
        val p = sec1Uncompressed(big, big)
        assertEquals(65, p.size)
        assertEquals(0xff.toByte(), p[1])
        assertFailsWith<IllegalArgumentException> { sec1Uncompressed(BigInteger.ONE.shiftLeft(256), BigInteger.ONE) }
    }

    @Test
    fun aWrappedKeyIsReadBackAndNothingElseIs() {
        val w = WrappedKey(ByteArray(12) { 1 }, ByteArray(48) { 2 })
        val bytes = w.encode()
        assertEquals(61, bytes.size)
        val back = WrappedKey.decode(bytes)
        assertContentEquals(w.iv, back.iv)
        assertContentEquals(w.sealed, back.sealed)
        assertFailsWith<IllegalArgumentException> { WrappedKey.decode(bytes.copyOf(60)) }
        assertFailsWith<IllegalArgumentException> { WrappedKey.decode(byteArrayOf(2) + bytes.copyOfRange(1, 61)) }
        assertFailsWith<IllegalArgumentException> { WrappedKey(ByteArray(11), ByteArray(48)) }
    }

    @Test
    fun aDismissedPromptIsNotShownAgainAtOnce() {
        var now = 0L
        val unlock = UnlockState(quietMillis = 60_000) { now }
        assertFalse(unlock.needed.value)
        unlock.ask()
        assertTrue(unlock.needed.value)
        unlock.dismissed()
        assertFalse(unlock.needed.value)
        now = 30_000
        unlock.ask()
        assertFalse(unlock.needed.value, "a background retry right after dismissing doesn't ask again")
        now = 61_000
        unlock.ask()
        assertTrue(unlock.needed.value)
        unlock.unlocked()
        assertFalse(unlock.needed.value)
        unlock.ask()
        assertTrue(unlock.needed.value)
    }

    @Test
    fun answerSaysWhetherThePersonUnlocked() = runBlocking {
        val unlock = UnlockState()
        unlock.ask()
        assertEquals(1, unlock.asks)
        val before = unlock.unlocks
        val waiting = async { unlock.answer(before, 10_000) }
        yield()
        unlock.unlocked()
        assertTrue(waiting.await())

        unlock.ask()
        val before2 = unlock.unlocks
        val dismissed = async { unlock.answer(before2, 10_000) }
        yield()
        unlock.dismissed()
        assertFalse(dismissed.await())
    }

    @Test
    fun answerGivesUpAfterTheTimeout() = runBlocking {
        val unlock = UnlockState()
        unlock.ask()
        assertFalse(unlock.answer(unlock.unlocks, 50))
        assertTrue(unlock.needed.value, "the prompt stays up for the person")
    }

    @Test
    fun aQuietAskIsStillCounted() {
        var now = 0L
        val unlock = UnlockState(quietMillis = 60_000) { now }
        unlock.ask()
        unlock.dismissed()
        unlock.ask()
        assertEquals(2, unlock.asks)
        assertFalse(unlock.needed.value)
    }

    @Test
    fun whenThePersonAsksTheDismissalIsForgotten() {
        var now = 0L
        val unlock = UnlockState(quietMillis = 60_000) { now }
        unlock.ask()
        unlock.dismissed()
        now = 10_000
        unlock.personAsked()
        unlock.ask()
        assertTrue(unlock.needed.value)
    }
}
