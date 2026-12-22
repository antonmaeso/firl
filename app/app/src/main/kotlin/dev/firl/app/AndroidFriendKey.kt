package dev.firl.app

import android.app.Activity
import dev.firl.platform.android.FriendAnswer
import dev.firl.platform.android.FriendRsaKey
import java.math.BigInteger
import java.security.KeyFactory
import java.security.interfaces.RSAPublicKey
import java.security.spec.X509EncodedKeySpec
import uniffi.firl_ffi.FriendKey
import uniffi.firl_ffi.KeyException
import uniffi.firl_ffi.KeyOp
import uniffi.firl_ffi.KeyOpResult

/**
 * The phone's friend key over the core's [FriendKey] port (ADR 0069): RSA keys
 * named by the core's key ids. Each operation returns at once; the answer
 * goes to [finish] (the node's `finishKeyOp`).
 *
 * Built: making a friend's RSA key (with the core's challenge), decrypting one
 * request under an unlock, deleting a key, and the owner's HMAC key with its
 * operation. Android uses RSA only, so ECDH and [publicKey] answer Unavailable.
 *
 * [activity] gives the activity the unlock prompt shows on (null when none is
 * open, which answers Unavailable).
 */
class AndroidFriendKey(
    private val activity: () -> Activity?,
    private val finish: (KeyOpResult) -> Unit,
) : FriendKey {
    /** Makes the owner's HMAC key on this phone (ADR 0069), if it isn't there. */
    override fun createKeys() {
        val act = activity() ?: throw KeyException.Unavailable()
        try {
            FriendRsaKey.createOwnerHmac(FriendRsaKey.hasStrongBiometric(act))
        } catch (e: Exception) {
            throw KeyException.Unavailable()
        }
    }

    override fun publicKey(): ByteArray {
        throw KeyException.Unavailable()
    }

    override fun startOp(requestId: String, op: KeyOp) {
        when (op) {
            is KeyOp.MakeRsa -> Thread {
                finish(makeRsa(requestId, hex(op.keyId), op.challenge))
            }.start()
            is KeyOp.DeleteRsa -> Thread {
                FriendRsaKey.delete(hex(op.keyId))
                finish(KeyOpResult(requestId = requestId, output = ByteArray(0), error = null))
            }.start()
            is KeyOp.RsaDecrypt -> {
                val act = activity()
                if (act == null) {
                    finishError(requestId, KeyException.Unavailable())
                    return
                }
                FriendRsaKey.decrypt(
                    act,
                    hex(op.keyId),
                    op.message,
                    FriendRsaKey.hasStrongBiometric(act),
                ) { answer -> finishAnswer(requestId, answer) }
            }
            is KeyOp.Hmac -> {
                val act = activity()
                if (act == null) {
                    finishError(requestId, KeyException.Unavailable())
                    return
                }
                FriendRsaKey.hmac(act, op.input, FriendRsaKey.hasStrongBiometric(act)) { answer ->
                    finishAnswer(requestId, answer)
                }
            }
            // ECDH isn't used on Android (RSA only, ADR 0069).
            is KeyOp.Agree -> finishError(requestId, KeyException.Unavailable())
        }
    }

    /** The output for the core: the modulus (256 bytes), then the attestation chain (ADR 0069). */
    private fun makeRsa(requestId: String, keyId: String, challenge: ByteArray): KeyOpResult {
        val act = activity() ?: return error(requestId, KeyException.Unavailable())
        return try {
            val der = FriendRsaKey.create(keyId, challenge, FriendRsaKey.hasStrongBiometric(act))
            val key = KeyFactory.getInstance("RSA").generatePublic(X509EncodedKeySpec(der)) as RSAPublicKey
            val modulus = fixed(key.modulus, 256)
            KeyOpResult(requestId = requestId, output = modulus + attestation(FriendRsaKey.attestationChain(keyId)), error = null)
        } catch (e: Exception) {
            error(requestId, KeyException.Unavailable())
        }
    }

    /** Format 1 (firl-attest): version byte 1, the count, then each certificate with a 2-byte length. */
    private fun attestation(chain: List<ByteArray>): ByteArray {
        val out = java.io.ByteArrayOutputStream()
        out.write(1)
        out.write(chain.size)
        for (cert in chain) {
            out.write(cert.size ushr 8)
            out.write(cert.size and 0xff)
            out.write(cert)
        }
        return out.toByteArray()
    }

    private fun finishAnswer(requestId: String, answer: FriendAnswer) {
        when (answer) {
            is FriendAnswer.Done -> finish(KeyOpResult(requestId = requestId, output = answer.output, error = null))
            is FriendAnswer.Cancelled, is FriendAnswer.TimedOut -> finishError(requestId, KeyException.Cancelled())
            is FriendAnswer.NoScreenLock, is FriendAnswer.Failed -> finishError(requestId, KeyException.Unavailable())
        }
    }

    private fun finishError(requestId: String, error: KeyException) = finish(error(requestId, error))

    private fun error(requestId: String, error: KeyException) =
        KeyOpResult(requestId = requestId, output = ByteArray(0), error = error)

    private fun fixed(value: BigInteger, size: Int): ByteArray {
        val bytes = value.toByteArray()
        val trimmed = if (bytes.size > size) bytes.copyOfRange(bytes.size - size, bytes.size) else bytes
        return ByteArray(size - trimmed.size) + trimmed
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
}
