package dev.firl.platform.android

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.KeyStoreException
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.security.keystore.UserNotAuthenticatedException
import android.util.Base64
import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.PublicKey
import java.security.interfaces.ECPublicKey
import java.security.interfaces.RSAPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPublicKeySpec
import java.security.spec.X509EncodedKeySpec
import java.time.Instant
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executor
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.KeyGenerator
import javax.crypto.Mac
import javax.crypto.SecretKey
import javax.crypto.SecretKeyFactory

/**
 * Dev build only, for the design "Recovery with friends, words and split key" (ADR 0069).
 * On the TEE (not StrongBox: ADR 0069 friend keys must work on all Android phones, and StrongBox
 * RSA decryption failed often on some phones), checks three keyed operations that each need a fresh unlock:
 *  - ECDH P-256 key agreement (only where BiometricPrompt can bind a KeyAgreement, API 37 and up),
 *  - RSA-2048 decryption with no padding, used for a blind signature (the candidate plan),
 *  - HMAC-SHA-256 (the owner's secret key is derived from an HMAC in the chip).
 *
 * For each: a use before any unlock (must fail); two uses under one unlock (the second
 * must be refused); a use under a second unlock (must work, and give the same output for
 * the same input). Times are printed. Reports what it saw; it decides nothing.
 *
 * Restart check: the first run keeps each key and a digest of its first output (never the
 * output itself, and the keys stay in the Keystore). A later run after a restart compares
 * digests. A key that is gone while its digest remains reports KEY LOST. Clearing the app's
 * data resets the check.
 */
object KeyCheck {

    private const val PREFS = "firl-keycheck"

    /** BiometricPrompt.CryptoObject(KeyAgreement) is available from this API level. */
    private const val KEY_AGREEMENT_PROMPT_API = 37

    private val fixedInput = "firl key check".toByteArray()

    /** Runs the check on a background thread and passes the report to [onResult] on the main thread. */
    fun run(activity: Activity, onResult: (String) -> Unit) {
        Thread {
            val report = StringBuilder()
            val runs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val runNumber = runs.getInt("runs", 0) + 1
            runs.edit().putInt("runs", runNumber).apply()
            val build = activity.packageManager.getPackageInfo(activity.packageName, 0)
            report.append("Run $runNumber at ${Instant.now()} (firl build ${build.versionName}, code ${build.longVersionCode})\n")
            report.append("Fingerprints or face changed since the last run: not detectable here. Friend keys are meant to survive that; if one is gone, the report says so.\n")
            report.append("Phone: ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (SDK ${Build.VERSION.SDK_INT})\n")
            val keyguard = activity.getSystemService(KeyguardManager::class.java)
            report.append("Screen lock set: ${keyguard?.isDeviceSecure}\n")
            if (Build.VERSION.SDK_INT >= 30) {
                val biometrics = activity.getSystemService(BiometricManager::class.java)
                    .canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG)
                report.append("Strong biometric: ${if (biometrics == BiometricManager.BIOMETRIC_SUCCESS) "yes" else "no (code $biometrics)"}\n")
            } else {
                report.append("Strong biometric: not checked before Android 11\n")
            }
            if (Build.VERSION.SDK_INT < 30) report.append("Android 9/10: the prompt has no PIN option here, so a per-use unlock needs a strong biometric.\n")
            report.append("TEE\n")
            val strongBox = false
            guard(report, "ECDH") { probeEcdh(activity, strongBox, report) }
            guard(report, "RSA") { probeRsa(activity, strongBox, report) }
            guard(report, "HMAC") { probeHmac(activity, strongBox, report) }
            report.append("\n")
            Handler(Looper.getMainLooper()).post { onResult(report.toString().trim()) }
        }.start()
    }

    private inline fun guard(report: StringBuilder, name: String, block: () -> Unit) {
        try {
            block()
        } catch (e: KeyPermanentlyInvalidatedException) {
            report.append("  $name FAILURE: KEY INVALIDATED although the friend key should survive a new fingerprint. This friend's piece is lost; the owner must choose a new friend.\n")
        } catch (e: Throwable) {
            report.append("  $name stopped: ${causes(e)}\n")
        }
    }

    // ---- ECDH -------------------------------------------------------------------

    private fun probeEcdh(activity: Activity, strongBox: Boolean, report: StringBuilder) {
        report.append("  ECDH P-256 (one unlock per use)\n")
        if (Build.VERSION.SDK_INT < KEY_AGREEMENT_PROMPT_API) {
            report.append("    not supported on this Android version (SDK ${Build.VERSION.SDK_INT}): an unlock can't be bound to a key agreement here\n")
            return
        }
        val alias = alias("ecdh", strongBox)
        val prefs = prefs(activity)
        val digestKey = "$alias.digest"
        val peerKey = "$alias.peer"
        val savedDigest = prefs.getString(digestKey, null)
        val start = startState(alias, savedDigest, report)
        if (start == Start.LOST) return

        val priv: PrivateKey
        val peer: PublicKey
        if (start == Start.RESTART) {
            priv = keyStore().getKey(alias, null) as PrivateKey
            peer = X509_EC.generatePublic(X509EncodedKeySpec(Base64.decode(prefs.getString(peerKey, null) ?: error("no saved peer"), Base64.NO_WRAP)))
        } else {
            try {
                priv = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore")
                    .apply { initialize(ecSpec(alias, strongBox)) }.generateKeyPair().private
            } catch (e: StrongBoxUnavailableException) {
                report.append("    StrongBox not available (not a failure)\n")
                return
            } catch (e: Exception) {
                report.append("    key not made: ${e.javaClass.simpleName}: ${e.message}\n")
                return
            }
            peer = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }.generateKeyPair().public
        }
        describeKey(KeyFactory.getInstance(priv.algorithm, "AndroidKeyStore").getKeySpec(priv, KeyInfo::class.java), report)

        report.append("    before any unlock: ${mustFail(runCatching { ecdhOnce(priv, peer) })}\n")

        val p1 = unlockThen(activity, BiometricPrompt.CryptoObject(agreement(priv))) { res ->
            val ka = res.cryptoObject?.keyAgreement ?: error("no key agreement from the unlock")
            Pair(
                timed { ka.doPhase(peer, true); ka.generateSecret() },
                timed { ka.doPhase(peer, true); ka.generateSecret() },
            )
        }
        val pair = p1.getOrNull()
        if (pair == null) {
            report.append("    prompt 1: ${p1.exceptionOrNull()?.message}\n")
        } else {
            report.append("    prompt 1, use 1: ${pair.first.text()} (expect 32 bytes, x only)\n")
            report.append("    prompt 1, use 2 under the same unlock: ${mustFail(pair.second.output)} (${pair.second.millis} ms)\n")
        }
        val firstOut = pair?.first?.output?.getOrNull()
        val firstDigest = firstOut?.let { sha256Hex(it) }
        if (start == Start.FRESH && firstDigest != null) {
            prefs.edit()
                .putString(peerKey, Base64.encodeToString(peer.encoded, Base64.NO_WRAP))
                .putString(digestKey, firstDigest)
                .apply()
            report.append("    saved the peer and the result digest for the restart check\n")
        }
        if (start == Start.RESTART) {
            report.append("    same output as the earlier run: ${firstDigest != null && firstDigest == savedDigest}\n")
        }

        val p2 = unlockThen(activity, BiometricPrompt.CryptoObject(agreement(priv))) { res ->
            val ka = res.cryptoObject?.keyAgreement ?: error("no key agreement from the unlock")
            timed { ka.doPhase(peer, true); ka.generateSecret() }
        }
        val u3 = p2.getOrNull()
        report.append("    prompt 2, use 3 under a new unlock: ${u3?.text() ?: "not run: ${p2.exceptionOrNull()?.message}"}\n")
        report.append("    same output as prompt 1: ${sameBytes(u3?.output?.getOrNull(), firstOut)}\n")

        val offCurve = runCatching { offCurvePublic(peer) }
        if (offCurve.isFailure) {
            report.append("    off-curve point could not be built here: ${offCurve.exceptionOrNull()?.javaClass?.simpleName}\n")
        } else {
            val badPeer = offCurve.getOrThrow()
            val p3 = unlockThen(activity, BiometricPrompt.CryptoObject(agreement(priv))) { res ->
                val ka = res.cryptoObject?.keyAgreement ?: error("no key agreement from the unlock")
                timed { ka.doPhase(badPeer, true); ka.generateSecret() }
            }
            report.append("    prompt 3, off-curve point: ${p3.getOrNull()?.text() ?: "not run: ${p3.exceptionOrNull()?.message}"} (must fail, or the app must check the point)\n")
        }
    }

    private fun ecSpec(alias: String, strongBox: Boolean): KeyGenParameterSpec {
        val builder = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_AGREE_KEY)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setUserAuthenticationRequired(true)
            .setIsStrongBoxBacked(strongBox)
            // Friend keys survive a new fingerprint (ADR 0069): a friend who adds a finger keeps their piece.
            .setInvalidatedByBiometricEnrollment(false)
        if (Build.VERSION.SDK_INT >= 30) builder.setUserAuthenticationParameters(0, authTypes())
        return builder.build()
    }

    private fun agreement(priv: PrivateKey): KeyAgreement =
        KeyAgreement.getInstance("ECDH", "AndroidKeyStore").apply { init(priv) }

    private fun ecdhOnce(priv: PrivateKey, peer: PublicKey): ByteArray =
        agreement(priv).run {
            doPhase(peer, true)
            generateSecret()
        }

    /** A P-256 public key whose point is not on the curve (x = 1, y = 1). */
    private fun offCurvePublic(peer: PublicKey): PublicKey {
        val params = (peer as ECPublicKey).params
        return X509_EC.generatePublic(ECPublicKeySpec(ECPoint(BigInteger.ONE, BigInteger.ONE), params))
    }

    // ---- RSA blind signature ------------------------------------------------------

    private fun probeRsa(activity: Activity, strongBox: Boolean, report: StringBuilder) {
        report.append("  RSA-2048, no padding (blind signature, one unlock per use)\n")
        val alias = alias("rsa", strongBox)
        val prefs = prefs(activity)
        val digestKey = "$alias.digest"
        val savedDigest = prefs.getString(digestKey, null)
        val start = startState(alias, savedDigest, report)
        if (start == Start.LOST) return

        val priv: PrivateKey
        val pub: RSAPublicKey
        if (start == Start.RESTART) {
            priv = keyStore().getKey(alias, null) as PrivateKey
            pub = keyStore().getCertificate(alias).publicKey as RSAPublicKey
        } else {
            try {
                val pair = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_RSA, "AndroidKeyStore")
                    .apply { initialize(rsaSpec(alias, strongBox)) }.generateKeyPair()
                priv = pair.private
                pub = pair.public as RSAPublicKey
            } catch (e: StrongBoxUnavailableException) {
                report.append("    StrongBox not available (not a failure)\n")
                return
            } catch (e: Exception) {
                report.append("    key not made: ${e.javaClass.simpleName}: ${e.message}\n")
                return
            }
        }
        describeKey(KeyFactory.getInstance(priv.algorithm, "AndroidKeyStore").getKeySpec(priv, KeyInfo::class.java), report)

        val n = pub.modulus
        val e = pub.publicExponent
        val size = (n.bitLength() + 7) / 8
        // Fixed test value t and blinding value r, so the chip's output is the same on every run.
        val t = BigInteger(1, sha256Bytes(fixedInput)).mod(n)
        val r = BigInteger(1, sha256Bytes("firl blind".toByteArray())).mod(n)
        if (r.gcd(n) != BigInteger.ONE) {
            report.append("    blinding value not invertible (unexpected)\n")
            return
        }
        val rInv = r.modInverse(n)
        // Blinded input c = t * r^e mod N. The chip returns c^d = t^d * r, so unblinding gives t^d.
        val input = fixedBytes(t.multiply(r.modPow(e, n)).mod(n), size)
        fun roundTrip(out: ByteArray): Boolean =
            BigInteger(1, out).multiply(rInv).mod(n).modPow(e, n) == t

        report.append("    before any unlock: ${mustFail(runCatching { rsaCipher(priv).doFinal(input) })}\n")

        val p1 = unlockThen(activity, BiometricPrompt.CryptoObject(rsaCipher(priv))) { res ->
            val c = res.cryptoObject?.cipher ?: error("no cipher from the unlock")
            Pair(timed { c.doFinal(input) }, timed { c.doFinal(input) })
        }
        val pair = p1.getOrNull()
        if (pair == null) {
            report.append("    prompt 1: ${p1.exceptionOrNull()?.message}\n")
        } else {
            val out = pair.first.output.getOrNull()
            report.append("    prompt 1, use 1: ${pair.first.text()}; round trip ok: ${out != null && roundTrip(out)}\n")
            report.append("    prompt 1, use 2 under the same unlock: ${mustFail(pair.second.output)} (${pair.second.millis} ms)\n")
        }
        val firstOut = pair?.first?.output?.getOrNull()
        val firstDigest = firstOut?.let { sha256Hex(it) }
        if (start == Start.FRESH && firstDigest != null) {
            prefs.edit().putString(digestKey, firstDigest).apply()
            report.append("    saved the result digest for the restart check\n")
        }
        if (start == Start.RESTART) {
            report.append("    same output as the earlier run: ${firstDigest != null && firstDigest == savedDigest}\n")
        }

        val p2 = unlockThen(activity, BiometricPrompt.CryptoObject(rsaCipher(priv))) { res ->
            val c = res.cryptoObject?.cipher ?: error("no cipher from the unlock")
            timed { c.doFinal(input) }
        }
        val u3 = p2.getOrNull()
        report.append("    prompt 2, use 3 under a new unlock: ${u3?.text() ?: "not run: ${p2.exceptionOrNull()?.message}"}\n")
        report.append("    same output as prompt 1: ${sameBytes(u3?.output?.getOrNull(), firstOut)}\n")
    }

    private fun rsaSpec(alias: String, strongBox: Boolean): KeyGenParameterSpec {
        val builder = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(2048)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setUserAuthenticationRequired(true)
            .setIsStrongBoxBacked(strongBox)
            // Friend keys survive a new fingerprint (ADR 0069): a friend who adds a finger keeps their piece.
            .setInvalidatedByBiometricEnrollment(false)
        if (Build.VERSION.SDK_INT >= 30) builder.setUserAuthenticationParameters(0, authTypes())
        return builder.build()
    }

    private fun rsaCipher(priv: PrivateKey): Cipher =
        // No provider name: Android's keystore ciphers are registered under an internal provider, so naming
        // "AndroidKeyStore" fails. init() with the keystore key picks the right one (same as FriendRsaKey).
        Cipher.getInstance("RSA/ECB/NoPadding").apply { init(Cipher.DECRYPT_MODE, priv) }

    // ---- HMAC -------------------------------------------------------------------

    private fun probeHmac(activity: Activity, strongBox: Boolean, report: StringBuilder) {
        report.append("  HMAC-SHA-256 (one unlock per use)\n")
        val alias = alias("hmac", strongBox)
        val prefs = prefs(activity)
        val digestKey = "$alias.digest"
        val savedDigest = prefs.getString(digestKey, null)
        val start = startState(alias, savedDigest, report)
        if (start == Start.LOST) return

        val key: SecretKey
        if (start == Start.RESTART) {
            key = keyStore().getKey(alias, null) as SecretKey
        } else {
            try {
                key = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_HMAC_SHA256, "AndroidKeyStore")
                    .apply { init(hmacSpec(alias, strongBox)) }.generateKey()
            } catch (e: StrongBoxUnavailableException) {
                report.append("    StrongBox not available (not a failure)\n")
                return
            } catch (e: Exception) {
                report.append("    key not made: ${e.javaClass.simpleName}: ${e.message}\n")
                return
            }
        }
        describeKey(SecretKeyFactory.getInstance(key.algorithm, "AndroidKeyStore").getKeySpec(key, KeyInfo::class.java) as KeyInfo, report)

        report.append("    before any unlock: ${mustFail(runCatching { hmacOnce(key) })}\n")

        val p1 = unlockThen(activity, BiometricPrompt.CryptoObject(hmacMac(key))) { res ->
            val mac = res.cryptoObject?.mac ?: error("no HMAC from the unlock")
            Pair(timed { mac.doFinal(fixedInput) }, timed { mac.doFinal(fixedInput) })
        }
        val pair = p1.getOrNull()
        if (pair == null) {
            report.append("    prompt 1: ${p1.exceptionOrNull()?.message}\n")
        } else {
            report.append("    prompt 1, use 1: ${pair.first.text()} (expect 32 bytes)\n")
            report.append("    prompt 1, use 2 under the same unlock: ${mustFail(pair.second.output)} (${pair.second.millis} ms)\n")
        }
        val firstOut = pair?.first?.output?.getOrNull()
        val firstDigest = firstOut?.let { sha256Hex(it) }
        if (start == Start.FRESH && firstDigest != null) {
            prefs.edit().putString(digestKey, firstDigest).apply()
            report.append("    saved the result digest for the restart check\n")
        }
        if (start == Start.RESTART) {
            report.append("    same output as the earlier run: ${firstDigest != null && firstDigest == savedDigest}\n")
        }

        val p2 = unlockThen(activity, BiometricPrompt.CryptoObject(hmacMac(key))) { res ->
            val mac = res.cryptoObject?.mac ?: error("no HMAC from the unlock")
            timed { mac.doFinal(fixedInput) }
        }
        val u3 = p2.getOrNull()
        report.append("    prompt 2, use 3 under a new unlock: ${u3?.text() ?: "not run: ${p2.exceptionOrNull()?.message}"}\n")
        report.append("    same output as prompt 1: ${sameBytes(u3?.output?.getOrNull(), firstOut)}\n")
    }

    private fun hmacSpec(alias: String, strongBox: Boolean): KeyGenParameterSpec {
        val builder = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setUserAuthenticationRequired(true)
            .setIsStrongBoxBacked(strongBox)
            // Friend keys survive a new fingerprint (ADR 0069): a friend who adds a finger keeps their piece.
            .setInvalidatedByBiometricEnrollment(false)
        if (Build.VERSION.SDK_INT >= 30) builder.setUserAuthenticationParameters(0, authTypes())
        return builder.build()
    }

    private fun hmacMac(key: SecretKey): Mac = Mac.getInstance("HmacSHA256").apply { init(key) }

    private fun hmacOnce(key: SecretKey): ByteArray = hmacMac(key).doFinal(fixedInput)

    // ---- shared helpers -----------------------------------------------------------

    private enum class Start { LOST, RESTART, FRESH }

    /** Decides from the saved digest and the Keystore whether this run starts afresh, restarts, or has lost the key. */
    private fun startState(alias: String, savedDigest: String?, report: StringBuilder): Start {
        val keyStore = keyStore()
        val have = keyStore.containsAlias(alias)
        return when {
            savedDigest != null && !have -> {
                report.append("    KEY LOST: an earlier run saved a result, but the Keystore has no key now (new setup needed)\n")
                Start.LOST
            }
            savedDigest != null -> {
                report.append("    earlier run found: checking the same key and output\n")
                Start.RESTART
            }
            have -> {
                keyStore.deleteEntry(alias)
                report.append("    removed a key from an earlier run that saved no result\n")
                Start.FRESH
            }
            else -> Start.FRESH
        }
    }

    /** One use of a keyed operation, timed. */
    private class Use(val output: Result<ByteArray>, val millis: Long) {
        fun text(): String = "${describe(output)} in $millis ms"
    }

    private fun timed(block: () -> ByteArray): Use {
        val t0 = System.nanoTime()
        val out = runCatching(block)
        return Use(out, (System.nanoTime() - t0) / 1_000_000)
    }

    /**
     * Shows the unlock prompt bound to [crypto] and waits up to 90 seconds. If the person
     * unlocks, runs [block] with the prompt's result and returns its value; otherwise failure.
     */
    private fun <T> unlockThen(
        activity: Activity,
        crypto: BiometricPrompt.CryptoObject,
        block: (BiometricPrompt.AuthenticationResult) -> T,
    ): Result<T> {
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
            builder.build().authenticate(
                crypto,
                CancellationSignal(),
                mainThread,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        confirmed = result
                        done.countDown()
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        done.countDown()
                    }
                },
            )
        }
        done.await(90, TimeUnit.SECONDS)
        val result = confirmed ?: return Result.failure(IllegalStateException("unlock not confirmed"))
        return runCatching { block(result) }
    }

    private fun describeKey(info: KeyInfo, report: StringBuilder) {
        val where = if (Build.VERSION.SDK_INT >= 31) "security level ${info.securityLevel}"
        else "inside hardware ${info.isInsideSecureHardware}"
        report.append("    key $where, unlock required ${info.isUserAuthenticationRequired}, " +
            "timeout ${info.userAuthenticationValidityDurationSeconds}s\n")
    }

    /** Biometric (strong) or the screen lock. Timeout 0 means every use needs its own unlock. */
    private fun authTypes(): Int =
        KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL

    private fun alias(kind: String, strongBox: Boolean): String =
        "firl-keycheck-$kind-" + if (strongBox) "sb" else "tee"

    private fun keyStore(): KeyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    private fun prefs(activity: Activity) = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private val X509_EC: KeyFactory get() = KeyFactory.getInstance("EC")

    private fun sameBytes(a: ByteArray?, b: ByteArray?): Boolean = a != null && b != null && a.contentEquals(b)

    private fun sha256Bytes(bytes: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").digest(bytes)

    private fun sha256Hex(bytes: ByteArray): String = sha256Bytes(bytes).joinToString("") { "%02x".format(it) }

    /** [x] as exactly [size] big-endian bytes. */
    private fun fixedBytes(x: BigInteger, size: Int): ByteArray {
        val raw = x.toByteArray()
        val src = if (raw.size > size) raw.copyOfRange(raw.size - size, raw.size) else raw
        val out = ByteArray(size)
        System.arraycopy(src, 0, out, size - src.size, src.size)
        return out
    }

    /** The keystore's own error text, walked down the cause chain: wrappers first, then the cause. */
    private fun causes(e: Throwable): String {
        val chain = generateSequence(e) { it.cause }.toList()
        val code = chain.filterIsInstance<KeyStoreException>().firstOrNull()?.numericErrorCode
        return chain.joinToString(" > ") { "${it.javaClass.simpleName}(${it.message})" } +
            (code?.let { " [keystore error code $it]" } ?: "")
    }

    /**
     * A use that must fail. It passes only when the cause chain has the keystore's "user not authenticated"
     * error; any other failure, or success, is reported as a FAIL with the causes.
     */
    private fun mustFail(r: Result<Any>): String {
        val e = r.exceptionOrNull() ?: return "FAIL: it succeeded (must fail)"
        val chain = generateSequence(e) { it.cause }.toList()
        return if (chain.any { it is UserNotAuthenticatedException }) {
            "PASS: not authenticated (${causes(e)})"
        } else {
            "FAIL: not the expected error (${causes(e)})"
        }
    }

    private fun describe(r: Result<Any>): String = r.fold(
        onSuccess = { if (it is ByteArray) "ok, ${it.size} bytes" else "ok" },
        onFailure = { "failed (${it.javaClass.simpleName}: ${it.message})" },
    )
}
