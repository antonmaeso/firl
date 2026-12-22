package dev.firl.platform.android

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
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory

/**
 * Dev build only, for the design "Recovery with friends, words and split key" (ADR 0069):
 * checks, on StrongBox and on TEE, whether this phone can
 *  - do P-256 ECDH with a key that needs a fresh unlock for each use, and
 *  - compute HMAC-SHA256 with a key that needs a fresh unlock for each use
 *    (the owner's secret key is derived from an HMAC in the chip, ADR 0069).
 *
 * Reports what it saw; it does not decide anything. Every line of the report is data
 * for the trial in the design doc. Never logs keys, points or outputs: only digests
 * are kept, to compare after a restart.
 *
 * Restart check: the first run keeps the keys, a fixed peer public key and digests of
 * the first outputs. A later run, after a restart of the app or the phone, uses the
 * same keys and says whether the outputs match. If a key is gone but its saved digest
 * remains, the run says KEY LOST. Clearing the app's data resets the check.
 */
object KeyCheck {

    private const val PREFS = "firl-keycheck"
    private val fixedMacInput = "firl key check".toByteArray()

    /** Runs the check on a background thread and passes the report to [onResult] on the main thread. */
    fun run(activity: Activity, onResult: (String) -> Unit) {
        Thread {
            val report = StringBuilder()
            report.append("Phone: ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})\n")
            try {
                checkEcdh(activity, strongBox = true, title = "StrongBox", report = report)
                checkEcdh(activity, strongBox = false, title = "TEE", report = report)
                checkHmac(activity, strongBox = true, title = "StrongBox HMAC", report = report)
                checkHmac(activity, strongBox = false, title = "TEE HMAC", report = report)
            } catch (e: Throwable) {
                report.append("Stopped: ${e.javaClass.simpleName}: ${e.message}\n")
            }
            Handler(Looper.getMainLooper()).post { onResult(report.toString().trim()) }
        }.start()
    }

    private fun checkEcdh(activity: Activity, strongBox: Boolean, title: String, report: StringBuilder) {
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
                    initialize(ecKeySpec(alias, strongBox))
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
        describeKey(info, report)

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
            report.append("  saved the peer and the result digest for the restart check\n")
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

    private fun checkHmac(activity: Activity, strongBox: Boolean, title: String, report: StringBuilder) {
        val alias = "firl-keycheck-hmac-" + if (strongBox) "sb" else "tee"
        val prefs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val digestPref = "$alias.digest"
        report.append("$title\n")

        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val haveKey = keyStore.containsAlias(alias)
        val savedDigest = prefs.getString(digestPref, null)

        if (savedDigest != null && !haveKey) {
            report.append("  KEY LOST: an earlier run saved a result, but the Keystore has no HMAC key now\n\n")
            return
        }
        val restart = haveKey && savedDigest != null
        if (haveKey && !restart) {
            keyStore.deleteEntry(alias)
            report.append("  removed an HMAC key from an earlier run that saved no result\n")
        }

        val key: SecretKey
        if (restart) {
            report.append("  earlier run found: checking the same key and output\n")
            key = keyStore.getKey(alias, null) as SecretKey
        } else {
            try {
                key = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, "AndroidKeyStore").apply {
                    init(hmacKeySpec(alias, strongBox))
                }.generateKey()
            } catch (e: StrongBoxUnavailableException) {
                report.append("  StrongBox not available on this phone (not a failure)\n\n")
                return
            } catch (e: Exception) {
                report.append("  HMAC key not made: ${e.javaClass.simpleName}: ${e.message}\n\n")
                return
            }
        }
        val info = SecretKeyFactory.getInstance(key.algorithm, "AndroidKeyStore")
            .getKeySpec(key, KeyInfo::class.java) as KeyInfo
        describeKey(info, report)

        val beforeUnlock = runCatching { hmac(key) }
        report.append("  HMAC before any unlock: ${describe(beforeUnlock)} (must fail)\n")

        val first = afterMacUnlock(activity, key) { hmacWith(it) }
        report.append("  HMAC after unlock 1: ${describe(first)} (expect 32 bytes)\n")
        val firstDigest = first.getOrNull()?.let { sha256Hex(it) }
        if (restart) {
            report.append("  same output as the earlier run: ${firstDigest != null && firstDigest == savedDigest}\n")
        } else if (firstDigest != null) {
            prefs.edit().putString(digestPref, firstDigest).apply()
            report.append("  saved the result digest for the restart check\n")
        }

        val second = afterMacUnlock(activity, key) { hmacWith(it) }
        report.append("  HMAC after unlock 2: ${describe(second)}\n")
        report.append("  same output as unlock 1: ${first.getOrNull() != null && second.getOrNull()?.contentEquals(first.getOrNull()!!) == true}\n")

        val withoutUnlock = runCatching { hmac(key) }
        report.append("  HMAC with no new unlock: ${describe(withoutUnlock)} (must fail)\n\n")
    }

    private fun describeKey(info: KeyInfo, report: StringBuilder) {
        val where = if (Build.VERSION.SDK_INT >= 31) "security level ${info.securityLevel}"
        else "inside hardware ${info.isInsideSecureHardware}"
        report.append("  key $where, unlock required ${info.isUserAuthenticationRequired}, " +
            "timeout ${info.userAuthenticationValidityDurationSeconds}s\n")
    }

    private fun ecKeySpec(alias: String, strongBox: Boolean): KeyGenParameterSpec {
        val builder = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_AGREE_KEY)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setUserAuthenticationRequired(true)
            .setIsStrongBoxBacked(strongBox)
        if (Build.VERSION.SDK_INT >= 30) {
            builder.setUserAuthenticationParameters(0, authTypes())
        }
        return builder.build()
    }

    private fun hmacKeySpec(alias: String, strongBox: Boolean): KeyGenParameterSpec {
        val builder = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setUserAuthenticationRequired(true)
            .setIsStrongBoxBacked(strongBox)
        if (Build.VERSION.SDK_INT >= 30) {
            builder.setUserAuthenticationParameters(0, authTypes())
        }
        return builder.build()
    }

    /** Biometric (strong) or the screen lock: 0 seconds means every use needs its own unlock. */
    private fun authTypes(): Int =
        KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL

    private fun ecdh(priv: PrivateKey, peer: PublicKey): ByteArray =
        KeyAgreement.getInstance("ECDH", "AndroidKeyStore").run {
            init(priv)
            doPhase(peer, true)
            generateSecret()
        }

    private fun hmac(key: SecretKey): ByteArray =
        Mac.getInstance("HmacSHA256").run {
            init(key)
            doFinal(fixedMacInput)
        }

    private fun hmacWith(mac: Mac): ByteArray = mac.doFinal(fixedMacInput)

    /** A P-256 public key whose point is not on the curve (x = 1, y = 1). */
    private fun offCurvePublic(peer: PublicKey): PublicKey {
        val params = (peer as ECPublicKey).params
        return KeyFactory.getInstance("EC").generatePublic(
            ECPublicKeySpec(ECPoint(BigInteger.ONE, BigInteger.ONE), params),
        )
    }

    /**
     * Asks for the phone's unlock and then runs [block]. Each call is one unlock.
     * Returns failure if the prompt is cancelled or times out.
     */
    private fun <T> afterUnlock(activity: Activity, block: () -> T): Result<T> {
        var outcome: Result<T> = Result.failure(IllegalStateException("unlock not confirmed"))
        waitForUnlock(activity, crypto = null, onSuccess = { outcome = runCatching(block) })
        return outcome
    }

    /**
     * Asks for the phone's unlock bound to [key]'s Mac (a CryptoObject), then runs [block]
     * with that Mac. Each call is one unlock.
     */
    private fun <T> afterMacUnlock(activity: Activity, key: SecretKey, block: (Mac) -> T): Result<T> {
        var outcome: Result<T> = Result.failure(IllegalStateException("unlock not confirmed"))
        val mac = runCatching { Mac.getInstance("HmacSHA256").apply { init(key) } }.getOrNull()
            ?: return Result.failure(IllegalStateException("could not start the HMAC"))
        waitForUnlock(activity, crypto = BiometricPrompt.CryptoObject(mac), onSuccess = { result ->
            outcome = runCatching { block(result.cryptoObject?.mac ?: error("unlock gave no HMAC")) }
        })
        return outcome
    }

    /** Shows the unlock prompt on the main thread and waits up to 90 seconds for the answer. */
    private fun waitForUnlock(
        activity: Activity,
        crypto: BiometricPrompt.CryptoObject?,
        onSuccess: (BiometricPrompt.AuthenticationResult) -> Unit,
    ) {
        val done = CountDownLatch(1)
        var confirmed: BiometricPrompt.AuthenticationResult? = null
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
            val callback = object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    confirmed = result
                    done.countDown()
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                    done.countDown()
                }
            }
            val prompt = builder.build()
            val cancel = CancellationSignal()
            if (crypto == null) prompt.authenticate(cancel, mainThread, callback)
            else prompt.authenticate(crypto, cancel, mainThread, callback)
        }
        done.await(90, TimeUnit.SECONDS)
        confirmed?.let(onSuccess)
    }

    private fun sha256Hex(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    private fun describe(r: Result<Any>): String = r.fold(
        onSuccess = { if (it is ByteArray) "ok, ${it.size} bytes" else "ok" },
        onFailure = { "failed (${it.javaClass.simpleName}: ${it.message})" },
    )
}
