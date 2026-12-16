package dev.firl.app

import dev.firl.domain.DevCodeCalls
import dev.firl.domain.FirlMessenger
import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import dev.firl.platform.AppFolder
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
 * Dev only (ADR 0033, K26): a phone with software keys kept in the app's
 * private files, meeting by touch and by shown, scanned or pasted codes.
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
    single<PhoneOpener> { DevPhoneOpener(get()) }
}
