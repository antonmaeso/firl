package dev.firl.app

import dev.firl.app.WordsRecoveryPort
import dev.firl.domain.FirlMessenger
import dev.firl.domain.FirlWordsRecovery
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import androidx.compose.runtime.Composable
import dev.firl.platform.AppFolder
import dev.firl.platform.PhoneTouch
import dev.firl.platform.QrScanner
import dev.firl.platform.android.BleTouch
import dev.firl.platform.android.FriendRsaKey
import dev.firl.platform.android.KeyPolicy
import dev.firl.platform.android.UnlockState
import org.koin.android.ext.koin.androidContext
import org.koin.dsl.module
import uniffi.firl_ffi.FirlNode

/** Release builds (ADR 0070): no screenshots, screen recordings or previews in Recents. */
internal const val SECURE_SCREENS = true

/** Release builds don't show Compose test tags to other apps as view ids (dev does, for Maestro). */
internal const val TEST_TAGS_AS_IDS = false

/**
 * The release variant's phone (ADR 0060, 0070): its identity and storage keys
 * live in the phone's hardware (Android Keystore) under [KeyPolicy.RELEASE]:
 * StrongBox or the TEE, never software, and a screen lock required. A phone
 * that can't keep them so, or whose key's attestation the core refuses, isn't
 * opened, and the set-up screen says why.
 *
 * Its default relay is the build's ([BuildConfig.DEFAULT_RELAY]): none in an
 * ordinary release build (the public test relay is dev only, ADR 0040), so
 * the person types theirs, or left empty the phone connects only directly;
 * n0's public European relay in the build for friends (`FIRL_DEFAULT_RELAY`,
 * ADR 0080, docs/running.md §5).
 * [openPhone] is `openHardwarePhone` with the app's context and unlock state.
 */
class HardwarePhoneOpener(
    private val folder: AppFolder,
    override val defaultRelay: String? = null,
    private val recovery: WordsRecoveryPort,
    private val openPhone: suspend (folder: String, policy: KeyPolicy, relayUrl: String?) -> FirlNode,
) : PhoneOpener {
    override suspend fun open(relayUrl: String?): Messenger {
        val node = cannotStart { openPhone(folder.path(), KeyPolicy.RELEASE, relayUrl) }
        // The old phone's warning and a friend's request run over this port in every build (ADR 0069).
        recovery.port = FirlWordsRecovery(node, keepsPieces = { !FriendRsaKey.friendTooOld() }, ownerFits = { !FriendRsaKey.ownerTooOld() })
        return FirlMessenger(node)
    }
}

/**
 * Release builds scan nothing (ADR 0068 point 12): they meet over
 * Bluetooth only (point 13), and their Meet screen never offers codes (ADR 0070).
 */
internal object NoQrScanner : QrScanner {
    @Composable
    override fun rememberScan(onCode: (String?) -> Unit): () -> Unit = {}
}

/** This variant's part of the wiring. */
val variantModule = module {
    single<PhoneOpener> {
        val context = androidContext()
        val unlock = get<UnlockState>()
        HardwarePhoneOpener(get(), BuildConfig.DEFAULT_RELAY, get()) { folder, policy, relay -> openHardwarePhone(context, folder, policy, unlock, relay) }
    }
    single<QrScanner> { NoQrScanner }
    // Bluetooth on every phone; NFC is dev only (ADR 0068 point 13).
    single<PhoneTouch> { BleTouch(touchLog(get())) }
}
