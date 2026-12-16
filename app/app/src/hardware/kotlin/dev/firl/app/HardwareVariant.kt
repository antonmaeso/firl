package dev.firl.app

import dev.firl.domain.FirlMessenger
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import dev.firl.platform.AppFolder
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
 * It has no default relay (the public test relay is dev only, ADR 0040): the
 * person types theirs; left empty, the phone connects only directly.
 * [openPhone] is `openHardwarePhone` with the app's context and unlock state.
 */
class HardwarePhoneOpener(
    private val folder: AppFolder,
    private val openPhone: suspend (folder: String, policy: KeyPolicy, relayUrl: String?) -> FirlNode,
) : PhoneOpener {
    override suspend fun open(relayUrl: String?): Messenger {
        val node = cannotStart { openPhone(folder.path(), KeyPolicy.RELEASE, relayUrl) }
        return FirlMessenger(node)
    }
}

/** This variant's part of the wiring. */
val variantModule = module {
    single<PhoneOpener> {
        val context = androidContext()
        val unlock = get<UnlockState>()
        HardwarePhoneOpener(get()) { folder, policy, relay -> openHardwarePhone(context, folder, policy, unlock, relay) }
    }
}
