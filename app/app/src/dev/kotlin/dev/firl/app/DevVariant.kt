package dev.firl.app

import android.content.Context
import dev.firl.domain.FirlWordsRecovery
import dev.firl.platform.android.FriendRsaKey
import dev.firl.domain.DevClock
import dev.firl.domain.DevCodeCalls
import dev.firl.domain.DevMail
import dev.firl.domain.FirlMessenger
import dev.firl.domain.MailReport
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import dev.firl.platform.AppFolder
import dev.firl.platform.PhoneTouch
import dev.firl.platform.QrScanner
import dev.firl.platform.android.CarrierTouch
import dev.firl.platform.android.KeyPolicy
import dev.firl.platform.android.UnlockState
import dev.firl.platform.android.hasScreenLock
import java.io.File
import org.koin.android.ext.koin.androidContext
import org.koin.dsl.module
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
 * Dev only: Compose test tags show as view ids, so the Maestro flows
 * (`e2e/`) can find e.g. recovery word 5 (`word-5`). Release builds don't.
 */
internal const val TEST_TAGS_AS_IDS = true

/**
 * Dev builds (ADR 0033, 0060): a new install keeps its keys in the Android
 * Keystore like a release build, but may fall back to software keys
 * (emulators) and asks for an unlock only on a phone with a screen lock; an
 * install from before hardware keys keeps its software keys (the `secrets`
 * file) until its data is cleared. The phone tests put [SOFTWARE_KEYS_FOR_TESTS]
 * in the folder first, so their phones use software keys too: they then
 * leave the Keystore keys of the person's own firl alone and need no unlock
 * (phone run 2026-12-15, findings 4 and 5). Meetings go without attestation, also by
 * shown, scanned or pasted codes (`DevCodeCalls`, ADR 0070).
 */
class DevPhoneOpener(
    private val context: Context,
    private val folder: AppFolder,
    private val unlock: UnlockState,
    private val recovery: WordsRecoveryPort,
) : PhoneOpener {
    /** iroh's public test relay, so a dev build works without set-up (ADR 0040). */
    override val defaultRelay: String by lazy { publicTestRelay() }

    override suspend fun open(relayUrl: String?): Messenger {
        val node = cannotStart {
            if (usesSoftwareKeys(File(folder.path()))) {
                FirlNode.openDev(folder.path(), relayUrl, false).also { node ->
                    node.attachFriendKey(SoftOwnerKey(File(folder.path())) { node.finishKeyOp(it) })
                }
            } else {
                openHardwarePhone(context, folder.path(), KeyPolicy.dev(hasScreenLock(context)), unlock, relayUrl)
            }
        }
        val clock = NodeClock(node, context)
        clock.restore()
        // The real recovery port (ADR 0069) for the dev route; the screens reach it through DI.
        recovery.port = FirlWordsRecovery(node, keepsPieces = { !FriendRsaKey.friendTooOld() }, ownerFits = { !FriendRsaKey.ownerTooOld() })
        return FirlMessenger(node, NodeCodes(node), devClock = clock, devMail = NodeMail(node))
    }
}

/** The file `scripts/phone-tests.py` puts in the phone's folder before firl starts there. */
internal const val SOFTWARE_KEYS_FOR_TESTS = "e2e-software-keys"

/** Whether the phone in [folder] opens with software keys: made so before ADR 0060, or by the phone tests. */
internal fun usesSoftwareKeys(folder: File): Boolean =
    File(folder, "secrets").exists() || File(folder, SOFTWARE_KEYS_FOR_TESTS).exists()

/** The dev library's meeting by code, which `:domain` can't call itself (ADR 0070, K61). */
private class NodeCodes(private val node: FirlNode) : DevCodeCalls {
    override fun meetCode(): String = node.meetCode()

    override fun whoseCode(code: String): Person = node.whoseCode(code)

    override suspend fun meet(code: String): Person? = node.meet(code)
}

/**
 * The dev library's clock moved on (ADR 0063 part 8), and how many friends
 * must vouch (ADR 0066), which is kept in the app's preferences and set
 * again at each start.
 */
private class NodeClock(private val node: FirlNode, context: Context) : DevClock {
    private val prefs = context.getSharedPreferences("dev-recovery", Context.MODE_PRIVATE)

    fun restore() = node.setVouchesNeeded(prefs.getInt(VOUCHES, 3).toUInt())

    override fun moveOn(hours: Int) = node.moveClockOn(hours.toUInt())

    override fun aheadHours(): Int = node.clockAheadHours().toInt()

    override fun vouchesNeeded(): Int = node.vouchesNeeded().toInt()

    override fun setVouchesNeeded(n: Int) {
        node.setVouchesNeeded(n.toUInt())
        prefs.edit().putInt(VOUCHES, vouchesNeeded()).apply()
    }

    private companion object {
        const val VOUCHES = "vouches-needed"
    }
}

/** The dev library's mailbox monitor (ADR 0043), which the release library doesn't have. */
private class NodeMail(private val node: FirlNode) : DevMail {
    override fun report(): MailReport = node.mailMonitor().let { m ->
        MailReport(m.held, m.left, m.toPass.toInt(), m.steps.map { MailReport.Step(it.at.toLong(), it.what) })
    }
}

/** This variant's part of the wiring. */
val variantModule = module {
    single<PhoneOpener> { DevPhoneOpener(androidContext(), get(), get(), get()) }
    single<QrScanner> { ZxingQrScanner() }
    // Bluetooth, or NFC if the person switches to it: dev only (ADR 0068 point 13).
    single<PhoneTouch> { CarrierTouch(androidContext(), get(), touchLog(get())) }
}
