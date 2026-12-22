package dev.firl.feature.settings

import android.app.Activity
import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.util.Base64
import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.PublicKey
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPublicKeySpec
import java.security.spec.X509EncodedKeySpec
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executor
import java.util.concurrent.TimeUnit
import javax.crypto.KeyAgreement

/**
 * Dev build only, for the design "Recovery with friends, words and split key" (ADR 0069):
 * checks whether this phone can do P-256 ECDH with a key that needs a fresh unlock for
 * each use, on StrongBox and on TEE. Shown only where the dev settings are.
 *
 * Reports what it saw; it does not decide anything. Every line of the report is data
 * for the trial in the design doc.
 *
 * Restart check: the first run keeps the key, a fixed peer public key and a digest of
 * the first output (never the output itself). A later run, after a restart of the app
 * or the phone, uses the same key and peer and says whether the digest matches.
 * If the key has gone but the saved result is still there, the run says KEY LOST.
 * Clearing the app's data resets the check.
 */
object KeyCheck {

    private const val PREFS = "firl-keycheck"

    /** Runs the check on a background thread and passes the report to [onResult] on the main thread. */
    fun run(activity: Activity, onResult: (String) -> Unit) {
        Thread {
            val report = StringBuilder()
            report.append("Phone: ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})\n")
            try {
                checkKey(activity, strongBox = true, title = "StrongBox", report = report)
                checkKey(activity, strongBox = false, title = "TEE", report = report)
            } catch (e: Throwable) {
                report.append("Stopped: ${e.javaClass.simpleName}: ${e.message}\n")
            }
            Handler(Looper.getMainLooper()).post { onResult(report.toString().trim()) }
        }.start()
    }

    private fun checkKey(activity: Activity, strongBox: Boolean, title: String, report: StringBuilder) {
        val alias = "firl-keycheck-" + if (strongBox) "sb" else "tee"
        val prefs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val peerPref = "$alias.peer"
        val digestPref = "$alias.digest"
        report.append("$title\n")

        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val haveKey = keyStore.containsAlias(alias)
        val savedPeer = prefs.getString(peerPref, null)
        val savedDigest = prefs.getString(digestPref, null)

        if (savedPeer != null && !haveKey) {
            report.append("  KEY LOST: an earlier run saved a result, but the Keystore has no key now (new setup needed)\n\n")
            return
        }
        val restart = haveKey && savedPeer != null && savedDigest != null
        if (haveKey && !restart) {
            // A key with no saved result cannot be compared; start again with a new one.
            keyStore.deleteEntry(alias)
            report.append("  removed a key from an earlier run that saved no result\n")
        }

        val priv: PrivateKey
        if (restart) {
            report.append("  earlier run found: checking the same key and output\n")
            priv = keyStore.getKey(alias, null) as PrivateKey
        } else {
            try {
                priv = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore").apply {
                    initialize(keySpec(alias, strongBox))
                }.generateKeyPair().private
            } catch (e: StrongBoxUnavailableException) {
                report.append("  StrongBox not available on this phone (not a failure)\n\n")
                return
            } catch (e: Exception) {
                report.append("  key not made: ${e.javaClass.simpleName}: ${e.message}\n\n")
                return
            }
        }

        val info = KeyFactory.getInstance(priv.algorithm, "AndroidKeyStore")
            .getKeySpec(priv, KeyInfo::class.java)
        val where = if (Build.VERSION.SDK_INT >= 31) "security level ${info.securityLevel}"
        else "inside hardware ${info.isInsideSecureHardware}"
        report.append("  key $where, unlock required ${info.isUserAuthenticationRequired}, " +
            "timeout ${info.userAuthenticationValidityDurationSeconds}s\n")

        val peer: PublicKey = if (restart) {
            KeyFactory.getInstance("EC").generatePublic(
                X509EncodedKeySpec(Base64.decode(savedPeer, Base64.NO_WRAP)),
            )
        } else {
            KeyPairGenerator.getInstance("EC").apply {
                initialize(ECGenParameterSpec("secp256r1"))
            }.generateKeyPair().public
        }

        val beforeUnlock = runCatching { ecdh(priv, peer) }
        report.append("  ECDH before any unlock: ${describe(beforeUnlock)} (must fail)\n")

        val first = afterUnlock(activity) { ecdh(priv, peer) }
        report.append("  ECDH after unlock 1: ${describe(first)} (expect 32 bytes, x only)\n")
        val firstBytes = first.getOrNull()
        val firstDigest = firstBytes?.let { sha256Hex(it) }
        if (restart) {
            report.append("  same output as the earlier run: ${firstDigest != null && firstDigest == savedDigest}\n")
        } else if (firstDigest != null) {
            prefs.edit()
                .putString(peerPref, Base64.encodeToString(peer.encoded, Base64.NO_WRAP))
                .putString(digestPref, firstDigest)
                .apply()
            report.append("  saved the peer and the result for the restart check\n")
        }

        val second = afterUnlock(activity) { ecdh(priv, peer) }
        report.append("  ECDH after unlock 2: ${describe(second)}\n")
        report.append("  same output as unlock 1: ${firstBytes != null && second.getOrNull()?.contentEquals(firstBytes) == true}\n")

        val withoutUnlock = runCatching { ecdh(priv, peer) }
        report.append("  ECDH with no new unlock: ${describe(withoutUnlock)} (must fail)\n")

        val offCurve = runCatching { offCurvePublic(peer) }
        if (offCurve.isSuccess) {
            val bad = afterUnlock(activity) { ecdh(priv, offCurve.getOrThrow()) }
            report.append("  off-curve point after unlock: ${describe(bad)} (must fail, or the app must check the point)\n\n")
        } else {
            report.append("  off-curve point could not be built here: ${offCurve.exceptionOrNull()?.javaClass?.simpleName}\n\n")
        }
    }

    private fun keySpec(alias: String, strongBox: Boolean): KeyGenParameterSpec {
        val builder = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_AGREE_KEY)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setUserAuthenticationRequired(true)
            .setIsStrongBoxBacked(strongBox)
        if (Build.VERSION.SDK_INT >= 30) {
            // 0 seconds: every use needs its own unlock, no timeout.
            builder.setUserAuthenticationParameters(
                0,
                KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
            )
        }
        return builder.build()
    }

    private fun ecdh(priv: PrivateKey, peer: PublicKey): ByteArray =
        KeyAgreement.getInstance("ECDH", "AndroidKeyStore").run {
            init(priv)
            doPhase(peer, true)
            generateSecret()
        }

    /** A P-256 public key whose point is not on the curve (x = 1, y = 1). */
    private fun offCurvePublic(peer: PublicKey): PublicKey {
        val params = (peer as ECPublicKey).params
        return KeyFactory.getInstance("EC").generatePublic(
            ECPublicKeySpec(ECPoint(BigInteger.ONE, BigInteger.ONE), params),
        )
    }

    /**
     * Asks for the phone's unlock (a biometric or device credential prompt) and then runs [block].
     * Each call is one unlock. Returns failure if the prompt is cancelled or times out.
     */
    private fun <T> afterUnlock(activity: Activity, block: () -> T): Result<T> {
        val done = CountDownLatch(1)
        var confirmed = false
        val mainThread = Executor { task -> Handler(Looper.getMainLooper()).post(task) }
        Handler(Looper.getMainLooper()).post {
            val builder = BiometricPrompt.Builder(activity)
                .setTitle("firl key check")
                .setDescription("Confirm to run the dev key check")
            if (Build.VERSION.SDK_INT >= 30) {
                builder.setAllowedAuthenticators(
                    BiometricManager.Authenticators.BIOMETRIC_STRONG or
                        BiometricManager.Authenticators.DEVICE_CREDENTIAL,
                )
            } else {
                builder.setNegativeButton("Cancel", mainThread) { _, _ -> done.countDown() }
            }
            builder.build().authenticate(
                CancellationSignal(),
                mainThread,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        confirmed = true
                        done.countDown()
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        done.countDown()
                    }
                },
            )
        }
        done.await(90, TimeUnit.SECONDS)
        if (!confirmed) return Result.failure(IllegalStateException("unlock not confirmed"))
        return runCatching(block)
    }

    private fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    private fun describe(r: Result<Any>): String = r.fold(
        onSuccess = { if (it is ByteArray) "ok, ${it.size} bytes" else "ok" },
        onFailure = { "failed (${it.javaClass.simpleName}: ${it.message})" },
    )
}
