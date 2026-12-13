// Runs the generated Kotlin against the real Rust library on this computer,
// without a phone. Start it with scripts/test-ffi.sh, which builds both.
plugins {
    kotlin("jvm") version "2.5.0"
}

repositories { mavenCentral() }

dependencies {
    implementation("net.java.dev.jna:jna:5.19.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")
    testImplementation(kotlin("test"))
}

val target = file("../../../target")
sourceSets["main"].kotlin.srcDir(target.resolve("kotlin"))

tasks.test {
    useJUnitPlatform()
    systemProperty("jna.library.path", target.resolve("debug").absolutePath)
    // A relay to run the relay test through; without it, that one is skipped.
    inputs.property("relay", System.getenv("FIRL_TEST_RELAY") ?: "")
    inputs.files(fileTree(target.resolve("debug")) { include("libfirl_ffi.*") })
    testLogging { events("passed", "skipped", "failed"); exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL }
}
