package dev.firl.app

import android.content.Context
import dev.firl.domain.DevCodeCalls
import dev.firl.domain.FirlMessenger
import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import dev.firl.platform.AppFolder
import dev.firl.platform.UnsupportedPhoneException
import dev.firl.platform.android.KeyPolicy
import dev.firl.platform.android.UnlockState
import dev.firl.platform.android.hasScreenLock
import java.io.File
import java.security.GeneralSecurityException
import org.koin.android.ext.koin.androidContext
import org.koin.dsl.module
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.FirlNode
import uniffi.firl_ffi.Person
import uniffi.firl_ffi.publicTestRelay

/**
 * Dev only (ADR 0033, 0070): screenshots stay possible, as the phone tests
 * read the QR codes in them (`scripts/phone-tests.py`). Release builds
 * block them.
 */
internal const val SECURE_SCREENS = false

/**
 * Dev builds (ADR 0033, 0060): a new install keeps its keys in the Android
 * Keystore like a release build, but may fall back to software keys
 * (emulators) and asks for an unlock only on a phone with a screen lock; an
 * install from before hardware keys keeps its software keys (the `secrets`
 * file) until its data is cleared. Meetings go without attestation, also by
 * shown, scanned or pasted codes (`DevCodeCalls`, ADR 0070).
 */
class DevPhoneOpener(
    private val context: Context,
    private val folder: AppFolder,
    private val unlock: UnlockState,
) : PhoneOpener {
    /** iroh's public test relay, so a dev build works without set-up (ADR 0040). */
    override val defaultRelay: String by lazy { publicTestRelay() }

    override suspend fun open(relayUrl: String?): Messenger {
        val node = try {
            if (File(folder.path(), "secrets").exists()) {
                FirlNode.openDev(folder.path(), relayUrl, false)
            } else {
                openHardwarePhone(context, folder.path(), KeyPolicy.dev(hasScreenLock(context)), unlock, relayUrl)
            }
        } catch (e: FirlException) {
            throw FirlProblem(FirlProblem.Kind.CANNOT_START, e.message.orEmpty())
        } catch (e: UnsupportedPhoneException) {
            throw FirlProblem(FirlProblem.Kind.CANNOT_START, e.message.orEmpty())
        } catch (e: GeneralSecurityException) {
            // The keystore failed, or the wrapped storage key didn't open.
            throw FirlProblem(FirlProblem.Kind.CANNOT_START, "the phone's keystore: ${e.javaClass.simpleName}")
        } catch (e: IllegalStateException) {
            throw FirlProblem(FirlProblem.Kind.CANNOT_START, e.message.orEmpty())
        }
        return FirlMessenger(node, NodeCodes(node))
    }
}

/** The dev library's meeting by code, which `:domain` can't call itself (ADR 0070, K61). */
private class NodeCodes(private val node: FirlNode) : DevCodeCalls {
    override fun meetCode(): String = node.meetCode()

    override fun whoseCode(code: String): Person = node.whoseCode(code)

    override suspend fun meet(code: String): Person? = node.meet(code)
}

/** This variant's part of the wiring. */
val variantModule = module {
    single<PhoneOpener> { DevPhoneOpener(androidContext(), get(), get()) }
}
