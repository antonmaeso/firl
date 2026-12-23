package dev.firl.app

import java.io.File
import java.nio.file.Files
import kotlin.test.assertContentEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.junit.jupiter.api.Test

class FileTouchTest {
    private val folder = Files.createTempDirectory("firl-touch").toFile()
    private val touch = FileTouch(folder)

    @Test
    fun swapsOnceForEachTouch() {
        assertNull(touch.swap { byteArrayOf(1) }, "nobody touched")
        File(folder, "in").writeText("0aff")
        assertNull(touch.swap { null }, "this phone takes no touch now")
        assertFalse(File(folder, "out").exists())
        assertContentEquals(byteArrayOf(10, -1), touch.swap { byteArrayOf(1, 2) })
        assertContentEquals(byteArrayOf(1, 2), File(folder, "out").readText().hexToByteArray())
        assertNull(touch.swap { byteArrayOf(3) }, "one touch, one swap")
    }

    /** The scripts and the app must agree on the name. */
    @Test
    fun theScriptsMakeTheSameFolder() {
        val scripts = generateSequence(File("").absoluteFile) { it.parentFile }.map { File(it, "scripts") }
            .first { File(it, "maestro-peer.py").exists() }
        for (name in listOf("maestro-peer.py", "maestro-tests.sh")) {
            assertTrue(File(scripts, name).readText().contains("files/phone/$TOUCH_BY_FILES_FOR_TESTS"), name)
        }
    }
}
