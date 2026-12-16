package dev.firl.app

import dev.firl.domain.FirlProblem
import dev.firl.domain.Messenger
import dev.firl.domain.PhoneOpener
import org.koin.dsl.module

/** Release builds (ADR 0070): no screenshots, screen recordings or previews in Recents. */
internal const val SECURE_SCREENS = true

/**
 * The release variant's phone: its keys are to live in the phone's
 * hardware (Android Keystore), which isn't built yet (K150). Until then it
 * can't open one, and says so on the set-up screen. It has no default relay:
 * the person types theirs (the public test relay is dev only, ADR 0040).
 */
class HardwarePhoneOpener : PhoneOpener {
    override suspend fun open(relayUrl: String?): Messenger =
        throw FirlProblem(FirlProblem.Kind.CANNOT_START, "this build can't keep keys in the phone's hardware yet")
}

/** This variant's part of the wiring. */
val variantModule = module {
    single<PhoneOpener> { HardwarePhoneOpener() }
}
