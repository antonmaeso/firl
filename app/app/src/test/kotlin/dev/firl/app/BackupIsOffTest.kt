package dev.firl.app

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.jupiter.api.Test
import org.w3c.dom.Element
import kotlin.test.assertEquals

/**
 * 🔒 Backup thief (docs/threat-model.md): nothing of the app goes to a
 * cloud backup or to a new phone (K26, ADR 0070). The built APK's merged
 * manifest is checked too, by scripts/check-release-apk.sh in CI.
 */
class BackupIsOffTest {
    private val android = "http://schemas.android.com/apk/res/android"

    private fun read(path: String): Element = DocumentBuilderFactory.newInstance()
        .apply { isNamespaceAware = true }
        .newDocumentBuilder().parse(File(path)).documentElement

    @Test
    fun theManifestTurnsBackupsOff() {
        val app = read("src/main/AndroidManifest.xml").getElementsByTagName("application").item(0) as Element
        assertEquals("false", app.getAttributeNS(android, "allowBackup"))
        assertEquals("false", app.getAttributeNS(android, "fullBackupContent"))
        assertEquals("@xml/no_backup", app.getAttributeNS(android, "dataExtractionRules"))
    }

    /** Android 12 and later ignore allowBackup for device transfer: the rules must exclude everything there too. */
    @Test
    fun theRulesExcludeEveryPlace() {
        val rules = read("src/main/res/xml/no_backup.xml")
        val everyPlace = setOf("root", "file", "database", "sharedpref", "external")
        for (kind in listOf("cloud-backup", "device-transfer")) {
            val section = rules.getElementsByTagName(kind).item(0) as Element
            val excluded = (0 until section.getElementsByTagName("exclude").length)
                .map { (section.getElementsByTagName("exclude").item(it) as Element).getAttribute("domain") }.toSet()
            assertEquals(everyPlace, excluded, kind)
            assertEquals(0, section.getElementsByTagName("include").length, "$kind includes nothing")
        }
    }

    /** A flavour's own manifest could turn them on again. */
    @Test
    fun noFlavourHasItsOwnManifest() {
        val others = File("src").listFiles()!!.filter { it.name != "main" && File(it, "AndroidManifest.xml").exists() }
        assertEquals(emptyList(), others.map { it.name })
    }
}
