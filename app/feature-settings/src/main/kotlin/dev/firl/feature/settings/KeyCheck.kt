package dev.firl.feature.settings

import android.app.Activity
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.PublicKey
import java.security.spec.ECGenParameterSpec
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
 */
object KeyCheck {

    /** Runs the check on a background thread and passes the report to [onResult] on the main thread. */
    fun run(activity: Activity, onResult: (String) -> Unit) {
        Thread {
            val report = StringBuilder()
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
        report.append("$title\n")
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        if (keyStore.containsAlias(alias)) keyStore.deleteEntry(alias)

        val priv: PrivateKey
        try {
            val pair = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore").apply {
                initialize(
                    KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_AGREE_KEY)
                        .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                        .setUserAuthenticationRequired(true)
                        .setIsStrongBoxBacked(strongBox)
                        .build(),
                )
            }.generateKeyPair()
            priv = pair.private
        } catch (e: Exception) {
            report.append("  key not made: ${e.javaClass.simpleName}: ${e.message}\n\n")
            return
        }

        val info = KeyFactory.getInstance(priv.algorithm, "AndroidKeyStore")
            .getKeySpec(priv, KeyInfo::class.java)
        val where = if (Build.VERSION.SDK_INT >= 31) "security level ${info.securityLevel}"
        else "inside hardware ${info.isInsideSecureHardware}"
        report.append("  key made, $where\n")

        val peer: PublicKey = KeyPairGenerator.getInstance("EC").apply {
            initialize(ECGenParameterSpec("secp256r1"))
        }.generateKeyPair().public

        val beforeUnlock = runCatching { ecdh(priv, peer) }
        report.append("  ECDH before any unlock: ${describe(beforeUnlock)}\n")

        val first = afterUnlock(activity) { ecdh(priv, peer) }
        report.append("  ECDH after unlock 1: ${describe(first)}\n")
        val second = afterUnlock(activity) { ecdh(priv, peer) }
        report.append("  ECDH after unlock 2: ${describe(second)}\n")

        val same = first.getOrNull()?.let { a -> second.getOrNull()?.contentEquals(a) }
        report.append("  outputs equal: ${same ?: "not both ok"}\n")

        val withoutUnlock = runCatching { ecdh(priv, peer) }
        report.append("  ECDH with no new unlock: ${describe(withoutUnlock)}\n\n")
    }

    private fun ecdh(priv: PrivateKey, peer: PublicKey): ByteArray =
        KeyAgreement.getInstance("ECDH", "AndroidKeyStore").run {
            init(priv)
            doPhase(peer, true)
            generateSecret()
        }

    /** Asks for the phone's unlock (a biometric prompt) and then runs [block]. */
    private fun <T> afterUnlock(activity: Activity, block: () -> T): Result<T> {
        val done = CountDownLatch(1)
        var confirmed = false
        val mainThread = Executor { task -> Handler(Looper.getMainLooper()).post(task) }
        Handler(Looper.getMainLooper()).post {
            BiometricPrompt.Builder(activity)
                .setTitle("firl key check")
                .setDescription("Confirm to run the dev key check")
                .setNegativeButton("Cancel", mainThread) { _, _ -> done.countDown() }
                .build()
                .authenticate(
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

    private fun describe(r: Result<Any>): String = r.fold(
        onSuccess = { if (it is ByteArray) "ok, ${it.size} bytes" else "ok" },
        onFailure = { "failed (${it.javaClass.simpleName}: ${it.message})" },
    )
}
