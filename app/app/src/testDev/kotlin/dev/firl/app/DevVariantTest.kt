package dev.firl.app

import java.io.File
import java.nio.file.Files
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.jupiter.api.Test

class DevVariantTest {
    @Test
    fun softwareKeysOnlyForOldInstallsAndThePhoneTests() {
        val folder = Files.createTempDirectory("firl-phone").toFile()
        try {
            assertFalse(usesSoftwareKeys(folder), "a new install uses the Keystore")
            File(folder, SOFTWARE_KEYS_FOR_TESTS).writeText("")
            assertTrue(usesSoftwareKeys(folder), "the phone tests leave the Keystore alone")
            File(folder, SOFTWARE_KEYS_FOR_TESTS).delete()
            File(folder, "secrets").writeText("")
            assertTrue(usesSoftwareKeys(folder), "an install from before ADR 0060")
        } finally {
            folder.deleteRecursively()
        }
    }

    /** The name the phone tests write; they and the app must agree. */
    @Test
    fun thePhoneTestsWriteTheSameName() {
        val script = generateSequence(File("").absoluteFile) { it.parentFile }
            .map { File(it, "scripts/phone-tests.py") }
            .first { it.exists() }
        assertTrue(script.readText().contains("\"$SOFTWARE_KEYS_FOR_TESTS\""))
    }
}
