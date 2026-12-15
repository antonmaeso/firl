package dev.firl.platform.android

import android.app.Activity
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal

/**
 * Shows the phone's own unlock prompt (fingerprint, face, or the screen
 * lock where the phone offers it) when the identity key needs it (ADR 0060).
 * Success opens the key for its reuse window; the core then signs what was
 * waiting.
 */
object UnlockPrompt {
    /** Asks the person to unlock, over [activity]. */
    fun show(activity: Activity, unlock: UnlockState) {
        val executor = activity.mainExecutor
        val builder = BiometricPrompt.Builder(activity)
            .setTitle("Unlock firl")
            .setSubtitle("Your key signs only after you unlock")
        when {
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.R -> builder.setAllowedAuthenticators(
                BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL,
            )
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q -> {
                @Suppress("DEPRECATION")
                builder.setDeviceCredentialAllowed(true)
            }
            else -> builder.setNegativeButton("Not now", executor) { _, _ -> unlock.dismissed() }
        }
        builder.build().authenticate(
            CancellationSignal(),
            executor,
            object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult?) = unlock.unlocked()

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) = unlock.dismissed()
            },
        )
    }
}
