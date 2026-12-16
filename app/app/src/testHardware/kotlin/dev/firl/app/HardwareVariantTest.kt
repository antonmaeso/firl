package dev.firl.app

import dev.firl.domain.FirlProblem
import dev.firl.platform.UnsupportedPhoneException
import dev.firl.platform.android.KeyPolicy
import java.security.KeyStoreException
import kotlinx.coroutines.runBlocking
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
        val opener = HardwarePhoneOpener({ "/data/firl" }) { folder, policy, relay ->
            asked += Triple(folder, policy, relay)
            throw fails
        }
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
