package dev.firl.platform.android

import dev.firl.platform.KeyProtectionLevel
import dev.firl.platform.KeyUnlock
import dev.firl.platform.UnsupportedPhoneException
import java.math.BigInteger
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull

// The parts of the hardware keys (ADR 0060) that need no Android: checked
// by JVM tests. The Keystore calls are in KeystoreSigner and KeystoreDbKey.

/**
 * The attestation challenge the identity key is made with. Must equal
 * `firl_attest::CHALLENGE` in the core, which refuses any other.
 */
val ATTESTATION_CHALLENGE: ByteArray = "firl/identity/1".toByteArray(Charsets.US_ASCII)

/** How the identity key must be kept. */
data class KeyPolicy(
    /** Accept a key the keystore keeps in software (emulators): dev builds only. */
    val allowSoftware: Boolean = false,
    /** The key works only for [unlockWindowSeconds] after the person unlocks. */
    val requireUserAuth: Boolean = true,
    /** How long one unlock lasts (ROADMAP 3.1: a short reuse window). */
    val unlockWindowSeconds: Int = 300,
) {
    companion object {
        /** What release builds require: hardware only, unlock required. */
        val RELEASE = KeyPolicy()

        /**
         * Dev builds: software keys allowed (emulators); an unlock is asked
         * only when the phone has a screen lock to ask for.
         */
        fun dev(phoneHasScreenLock: Boolean) = KeyPolicy(allowSoftware = true, requireUserAuth = phoneHasScreenLock)
    }

    /** Throws [UnsupportedPhoneException] if a key kept at [level] isn't good enough. */
    fun check(level: KeyProtectionLevel) {
        if (level == KeyProtectionLevel.SOFTWARE && !allowSoftware) {
            throw UnsupportedPhoneException("This phone can't keep keys in secure hardware")
        }
    }

    /** Throws [UnsupportedPhoneException] if the key must ask for an unlock the phone can't give. */
    fun checkScreenLock(phoneHasScreenLock: Boolean) {
        if (requireUserAuth && !phoneHasScreenLock) {
            throw UnsupportedPhoneException("Set a screen lock (PIN, pattern or password) first")
        }
    }
}

/** A P-256 point as SEC1 uncompressed bytes: `04 ‖ x ‖ y`, 32 bytes each. */
fun sec1Uncompressed(x: BigInteger, y: BigInteger): ByteArray {
    fun fixed(n: BigInteger): ByteArray {
        val b = n.toByteArray()
        require(n.signum() >= 0 && n.bitLength() <= 256) { "not a P-256 coordinate" }
        return ByteArray(32 - minOf(b.size, 32)) + b.takeLast(32).toByteArray()
    }
    return byteArrayOf(4) + fixed(x) + fixed(y)
}

/**
 * The storage key as kept on disk, wrapped by the hardware AES key:
 * format 1 ‖ the 12-byte GCM nonce ‖ the 32-byte key encrypted with its
 * 16-byte tag.
 */
class WrappedKey(val iv: ByteArray, val sealed: ByteArray) {
    init {
        require(iv.size == IV_SIZE && sealed.size == SEALED_SIZE) { "not a wrapped storage key" }
    }

    /** The bytes to keep. */
    fun encode(): ByteArray = byteArrayOf(FORMAT) + iv + sealed

    companion object {
        const val FORMAT: Byte = 1
        const val IV_SIZE = 12
        const val SEALED_SIZE = 32 + 16

        /** What GCM authenticates with the key: names what it is. */
        val LABEL: ByteArray = "firl/storage/1".toByteArray(Charsets.US_ASCII)

        /** Reads kept bytes; throws [IllegalArgumentException] if they aren't a wrapped key. */
        fun decode(bytes: ByteArray): WrappedKey {
            require(bytes.size == 1 + IV_SIZE + SEALED_SIZE && bytes[0] == FORMAT) { "not a wrapped storage key" }
            return WrappedKey(bytes.copyOfRange(1, 1 + IV_SIZE), bytes.copyOfRange(1 + IV_SIZE, bytes.size))
        }
    }
}

/**
 * [KeyUnlock] for the Keystore signer. A refused signature asks for an
 * unlock; if the person dismissed the prompt, it isn't asked again for
 * [quietMillis], so background retries don't keep showing it.
 *
 * [asks] and [unlocks] count, so a caller can tell whether its attempt
 * needed an unlock and whether the person then gave one ([answer]).
 */
class UnlockState(
    private val quietMillis: Long = 60_000,
    private val clock: () -> Long = System::currentTimeMillis,
) : KeyUnlock {
    private val state = MutableStateFlow(false)
    private var dismissedAt: Long? = null

    override val needed: StateFlow<Boolean> = state.asStateFlow()

    /** How many times a signature asked for an unlock (shown or kept quiet). */
    @Volatile
    var asks: Int = 0
        private set

    /** How many times the person unlocked. */
    @Volatile
    var unlocks: Int = 0
        private set

    /** A signature needs an unlock. */
    @Synchronized
    fun ask() {
        asks++
        val quiet = dismissedAt?.let { clock() - it < quietMillis } ?: false
        if (!quiet) state.value = true
    }

    @Synchronized
    override fun unlocked() {
        dismissedAt = null
        unlocks++
        state.value = false
    }

    /** The person asked for something that may need an unlock (e.g. tapped Start): forget a dismissal, so it asks. */
    @Synchronized
    fun personAsked() {
        dismissedAt = null
    }

    /** The person dismissed the prompt (or it failed). */
    @Synchronized
    fun dismissed() {
        dismissedAt = clock()
        state.value = false
    }

    /**
     * Waits until the prompt is answered (or [timeoutMillis] passes) and says
     * whether the person unlocked since [unlocks] was [unlocksBefore].
     */
    suspend fun answer(unlocksBefore: Int, timeoutMillis: Long): Boolean {
        withTimeoutOrNull(timeoutMillis) { state.first { !it } }
        return unlocks > unlocksBefore
    }
}
