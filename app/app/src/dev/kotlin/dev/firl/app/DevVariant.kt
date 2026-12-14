package dev.firl.app

import dev.firl.domain.FirlMessenger
import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import dev.firl.platform.AppFolder
import org.koin.dsl.module
import uniffi.firl_ffi.FirlException
import uniffi.firl_ffi.FirlNode
import uniffi.firl_ffi.publicTestRelay

/**
 * Dev only (ADR 0033, K26): a phone with software keys kept in the app's
 * private files, meeting by shown, scanned or pasted codes.
 */
class DevPhoneOpener(private val folder: AppFolder) : PhoneOpener {
    /** iroh's public test relay, so a dev build works without set-up (ADR 0040). */
    override val defaultRelay: String by lazy { publicTestRelay() }

    override suspend fun open(relayUrl: String?): Messenger {
        val node = try {
            FirlNode.openDev(folder.path(), relayUrl, false)
        } catch (e: FirlException) {
            throw FirlProblem(FirlProblem.Kind.CANNOT_START, e.message.orEmpty())
        }
        return FirlMessenger(node)
    }
}

/** This variant's part of the wiring. */
val variantModule = module {
    single<PhoneOpener> { DevPhoneOpener(get()) }
}
