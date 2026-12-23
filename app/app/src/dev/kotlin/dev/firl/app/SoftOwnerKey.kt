package dev.firl.app

import java.io.File
import java.security.SecureRandom
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import uniffi.firl_ffi.FriendKey
import uniffi.firl_ffi.KeyException
import uniffi.firl_ffi.KeyOp
import uniffi.firl_ffi.KeyOpResult

/**
 * Dev only, for the phone tests ([SOFTWARE_KEYS_FOR_TESTS]): the owner's recovery key (ADR 0069) as a
 * file in the test phone's folder, so a setup runs without an unlock or a screen lock (emulators).
 * It protects nothing. A friend's key stays hardware only: such a phone can't hold a piece.
 */
internal class SoftOwnerKey(folder: File, private val finish: (KeyOpResult) -> Unit) : FriendKey {
    private val file = File(folder, "e2e-owner-key")

    override fun createKeys() = Unit

    override fun publicKey(): ByteArray = throw KeyException.Unavailable()

    override fun startOp(requestId: String, op: KeyOp) {
        // Off the caller's thread: the core may hold its lock while it asks.
        Thread {
            finish(
                if (op is KeyOp.Hmac) {
                    KeyOpResult(requestId, hmac(op.input), null)
                } else {
                    KeyOpResult(requestId, ByteArray(0), KeyException.Unavailable())
                },
            )
        }.start()
    }

    @Synchronized
    private fun hmac(input: ByteArray): ByteArray {
        if (!file.exists()) file.writeBytes(ByteArray(32).also(SecureRandom()::nextBytes))
        return Mac.getInstance("HmacSHA256").run {
            init(SecretKeySpec(file.readBytes(), "HmacSHA256"))
            doFinal(input)
        }
    }
}
