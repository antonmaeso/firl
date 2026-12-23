package dev.firl.platform.android

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * The friend key's unlock prompts (ADR 0069). A key operation queues a request
 * here instead of holding an activity, so an answer can come while the app is
 * in the background, and a rotation during a prompt just shows it again. The
 * activity shows the head of the queue with [show] (from a composable keyed on
 * [requests]) and forwards the credential result to [onActivityResult].
 */
object FriendPrompts {
    /** One thing the person has to confirm. Each request answers once. */
    sealed interface Request {
        /**
         * A fingerprint, face or PIN for one use of [crypto]. [onUsed] gets the
         * crypto object after the unlock; [onFailed] gets the BiometricPrompt
         * error code (or -1 when the unlock gave no key).
         */
        class Biometric(
            val title: String,
            val description: String,
            val crypto: BiometricPrompt.CryptoObject,
            val onUsed: (BiometricPrompt.CryptoObject) -> Unit,
            val onFailed: (Int) -> Unit,
        ) : Request

        /** The phone's screen-lock check, which opens a key's window (Android 9 and 10). */
        class Credential(
            val intent: Intent,
            val onResult: (Boolean) -> Unit,
        ) : Request
    }

    private const val CREDENTIAL_REQUEST = 0x6672

    private val queue = ArrayDeque<Request>()
    private val head = MutableStateFlow<Request?>(null)
    private var waitingCredential: Request.Credential? = null

    /** The request the activity should show now, or null. */
    val requests: StateFlow<Request?> = head.asStateFlow()

    /** Adds a request to the queue; the activity shows it when it's first. */
    @Synchronized
    fun enqueue(request: Request) {
        queue.addLast(request)
        if (head.value == null) head.value = queue.first()
    }

    /** Shows [request] on [activity]. Safe to call again after a rotation. */
    fun show(activity: Activity, request: Request) {
        when (request) {
            is Request.Biometric -> showBiometric(activity, request)
            is Request.Credential -> synchronized(this) {
                if (waitingCredential === request) return
                waitingCredential = request
                activity.startActivityForResult(request.intent, CREDENTIAL_REQUEST)
            }
        }
    }

    /** The activity's result. Returns true if it was the credential check this module started. */
    fun onActivityResult(requestCode: Int, resultCode: Int): Boolean {
        if (requestCode != CREDENTIAL_REQUEST) return false
        val waiting = synchronized(this) {
            val w = waitingCredential
            waitingCredential = null
            w
        } ?: return true
        finish(waiting)
        waiting.onResult(resultCode == Activity.RESULT_OK)
        return true
    }

    /**
     * Whether the phone can use a strong biometric now. Android 9 and 10 can't be asked for the
     * strength, so there the keystore decides: see [FriendRsaKey.perUseKeyWorks].
     */
    fun hasStrongBiometric(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < 30) return FriendRsaKey.perUseKeyWorks()
        val manager = context.getSystemService(BiometricManager::class.java)
        return manager.canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) ==
            BiometricManager.BIOMETRIC_SUCCESS
    }

    @Synchronized
    private fun finish(request: Request) {
        if (queue.firstOrNull() === request) queue.removeFirst() else queue.remove(request)
        head.value = queue.firstOrNull()
    }

    private fun showBiometric(activity: Activity, request: Request.Biometric) {
        val executor = activity.mainExecutor
        val builder = BiometricPrompt.Builder(activity)
            .setTitle(request.title)
            .setDescription(request.description)
        if (Build.VERSION.SDK_INT >= 30) {
            builder.setAllowedAuthenticators(
                BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL,
            )
        } else {
            builder.setNegativeButton("Cancel", executor) { _, _ ->
                finish(request)
                request.onFailed(BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED)
            }
        }
        builder.build().authenticate(
            request.crypto,
            CancellationSignal(),
            executor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    finish(request)
                    val crypto = result.cryptoObject
                    if (crypto == null) request.onFailed(-1) else request.onUsed(crypto)
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
                    finish(request)
                    request.onFailed(errorCode)
                }
            },
        )
    }
}
