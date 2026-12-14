package dev.firl.architecture

import com.lemonappdev.konsist.api.Konsist
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** PLAN.md 17.5 and 17.6: who may import what. */
class ModuleRulesTest {
    private val root = File(System.getProperty("user.dir")).parentFile

    /** Every Kotlin file of the app's modules, with the module it's in. */
    private val files = Konsist.scopeFromProject().files
        .filterNot { it.path.contains("/build/") }
        .map { file -> moduleOf(file.path) to file }
        .filter { (module, _) -> module != null }

    private fun moduleOf(path: String): String? {
        val rel = File(path).relativeTo(root).invariantSeparatorsPath
        return rel.substringBefore('/').takeIf { rel.contains('/') && File(root, "${rel.substringBefore('/')}/build.gradle.kts").exists() }
    }

    @Test
    fun androidOnlyInPlatformAndroidAndApp() {
        val allowed = setOf("platform-android", "app")
        val wrong = files.filter { (module, _) -> module !in allowed }
            .flatMap { (module, f) -> f.imports.filter { it.name.startsWith("android.") }.map { "$module: ${f.name} imports ${it.name}" } }
        assertEquals(emptyList(), wrong)
    }

    @Test
    fun featuresDontUseEachOther() {
        val wrong = files.filter { (module, _) -> module!!.startsWith("feature-") }.flatMap { (module, f) ->
            val mine = "dev.firl.feature.${module!!.removePrefix("feature-")}"
            f.imports.filter { it.name.startsWith("dev.firl.feature.") && !it.name.startsWith(mine) }
                .map { "$module: ${f.name} imports ${it.name}" }
        }
        assertEquals(emptyList(), wrong)
    }

    @Test
    fun onlyAppAndPlatformAndroidUsePlatformAndroid() {
        val allowed = setOf("platform-android", "app")
        val wrong = files.filter { (module, _) -> module !in allowed }
            .flatMap { (module, f) -> f.imports.filter { it.name.startsWith("dev.firl.platform.android") }.map { "$module: ${f.name}" } }
        assertEquals(emptyList(), wrong)
    }

    @Test
    fun screensReachTheCoreOnlyThroughDomain() {
        // The generated bindings (uniffi.*) are for :core-bridge, :domain and
        // the app's wiring; features see only plain models.
        val allowed = setOf("core-bridge", "domain", "app")
        val wrong = files.filter { (module, _) -> module !in allowed && module != "architecture-tests" }
            .flatMap { (module, f) -> f.imports.filter { it.name.startsWith("uniffi.") }.map { "$module: ${f.name} imports ${it.name}" } }
        assertEquals(emptyList(), wrong)
    }

    @Test
    fun gradleDependenciesFollowTheTable() {
        // PLAN.md 17.5: who may depend on which module.
        val allowed = mapOf(
            "core-bridge" to setOf(),
            "domain" to setOf("core-bridge"),
            "platform-api" to setOf(),
            "platform-android" to setOf("platform-api"),
            "designsystem" to setOf(),
            "testing" to setOf("domain"),
            "architecture-tests" to setOf(),
        )
        val features = setOf("domain", "designsystem", "platform-api", "testing")
        val modules = root.listFiles()!!.filter { File(it, "build.gradle.kts").exists() }
        assertTrue(modules.size >= 10, "found the modules")
        val wrong = modules.flatMap { dir ->
            val name = dir.name
            val uses = Regex("""project\(":([a-z-]+)"\)""").findAll(File(dir, "build.gradle.kts").readText()).map { it.groupValues[1] }.toSet()
            val may = when {
                name == "app" -> uses
                name.startsWith("feature-") -> features
                else -> allowed[name] ?: emptySet()
            }
            (uses - may).map { "$name may not depend on :$it" }
        }
        assertEquals(emptyList(), wrong)
    }

    /**
     * A text field whose text comes back from the view model a moment later
     * loses and repeats letters on a busy phone (found by phone-tests.py).
     */
    @Test
    fun whatIsTypedComesBackAtOnce() {
        val fields = files.filter { (module, f) -> module!!.startsWith("feature-") && f.text.contains("TextField(") }
        assertTrue(fields.size >= 6, "found the text fields")
        val wrong = fields.filterNot { (_, f) -> f.text.contains("collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)") }
            .map { (module, f) -> "$module: ${f.name}" }
        assertEquals(emptyList(), wrong)
    }

    @Test
    fun testHelpersAreOnlyForTests() {
        val wrong = root.listFiles()!!.filter { File(it, "build.gradle.kts").exists() }.flatMap { dir ->
            File(dir, "build.gradle.kts").readLines()
                .filter { it.contains("project(\":testing\")") && !it.trim().startsWith("test") && !it.trim().startsWith("api(") }
                .map { "${dir.name}: $it" }
        }.filterNot { it.startsWith("testing:") }
        assertEquals(emptyList(), wrong)
    }
}
