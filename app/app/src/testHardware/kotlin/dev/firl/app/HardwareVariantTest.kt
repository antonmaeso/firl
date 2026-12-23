package dev.firl.app

import dev.firl.domain.FirlProblem
import dev.firl.domain.PhoneSession
import dev.firl.platform.UnsupportedPhoneException
import dev.firl.platform.android.KeyPolicy
import java.security.KeyStoreException
import kotlinx.coroutines.runBlocking
import dev.firl.domain.DebugLog
import dev.firl.platform.PhoneTouch
import dev.firl.platform.android.BleTouch
import org.koin.dsl.koinApplication
import org.koin.dsl.module
import kotlin.test.assertIs
import org.junit.jupiter.api.Test
import uniffi.firl_ffi.FirlException
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The release variant's choices (ADR 0060, 0070). */
class HardwareVariantTest {
    private class Opening(val fails: Exception) {
        val asked = mutableListOf<Triple<String, KeyPolicy, String?>>()
        val opener = HardwarePhoneOpener({ "/data/firl" }, recovery = WordsRecoveryPort()) { folder, policy, relay ->
            asked += Triple(folder, policy, relay)
            throw fails
        }
    }

    /** Release builds meet over Bluetooth on every phone, with no NFC to choose (ADR 0068 point 13). */
    @Test
    fun meetingIsOverBluetooth() {
        val koin = koinApplication { modules(module { single { DebugLog(file = null) } }, variantModule) }.koin
        val touch = koin.get<PhoneTouch>()
        assertIs<BleTouch>(touch)
        assertTrue(touch.byBluetooth)
        assertFalse(touch.canChoose)
    }

    /** 🔒 No screenshots of a release build. */
    @Test
    fun screensAreSecure() = assertTrue(SECURE_SCREENS)

    /** 🔒 Test tags (e.g. `word-5` on a recovery word) aren't view ids other apps can look up. */
    @Test
    fun testTagsAreNotViewIds() = assertFalse(TEST_TAGS_AS_IDS)

    /** 🔒 No test relay (dev only, ADR 0040): the person types theirs. */
    @Test
    fun thereIsNoDefaultRelay() = assertNull(Opening(IllegalStateException()).opener.defaultRelay)

    /** A build for friends starts new phones on its relay (n0's public one); the person can still change it. */
    @Test
    fun aBuildsRelayIsTheDefault() {
        val session = PhoneSession(HardwarePhoneOpener({ "/data/firl" }, "https://firl.example.org", WordsRecoveryPort()) { _, _, _ -> error("not opened") })
        assertEquals("https://firl.example.org", session.relayFor(null))
        assertEquals("https://firl.example.org", session.relayFor("  "))
        assertEquals("https://other.example.org", session.relayFor("https://other.example.org"))
    }

    /** 🔒 The build's relay, if any, is an https address (checked by the build too), never plain http. */
    @Test
    fun theBuildsRelayIsHttpsOrNone() {
        val relay = BuildConfig.DEFAULT_RELAY
        assertTrue(relay == null || Regex("^https://[A-Za-z0-9.-]+(:[0-9]+)?$").matches(relay), "$relay")
    }

    /** 🔒 The phone is opened with the strict policy: hardware only, a screen lock required (ADR 0060). */
    @Test
    fun theReleasePolicyIsUsed() {
        val o = Opening(FirlException.CannotStart("the key's attestation doesn't pass"))
        assertFailsWith<FirlProblem> { runBlocking { o.opener.open("https://relay.example") } }
        val expected: List<Triple<String, KeyPolicy, String?>> = listOf(Triple("/data/firl", KeyPolicy.RELEASE, "https://relay.example"))
        assertEquals(expected, o.asked.toList())
        assertEquals(false, o.asked.single().second.allowSoftware)
        assertEquals(true, o.asked.single().second.requireUserAuth)
    }

    /** 🔒 A refused key, a phone without secure hardware or a screen lock, or a failed keystore: nothing opens, and the set-up screen says why. */
    @Test
    fun whatStopsOpeningIsShown() {
        for (fails in listOf(
            FirlException.CannotStart("the key's attestation doesn't pass"),
            UnsupportedPhoneException("Set a screen lock (PIN, pattern or password) first"),
            KeyStoreException("no StrongBox"),
        )) {
            val e = assertFailsWith<FirlProblem> { runBlocking { Opening(fails).opener.open(null) } }
            assertEquals(FirlProblem.Kind.CANNOT_START, e.kind)
        }
    }
}
