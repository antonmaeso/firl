// Runs the generated Kotlin bindings against the Rust library on the desktop JVM,
// so the Rust <-> Kotlin bridge is tested without a phone.
plugins {
    kotlin("jvm") version "2.5.0"
}

repositories { mavenCentral() }

dependencies {
    implementation("net.java.dev.jna:jna:5.19.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")
    testImplementation(kotlin("test"))
}

kotlin { jvmToolchain(21) }

// Use the bindings generated from the Rust crate instead of copying them.
sourceSets["main"].kotlin.srcDir("../generated-kotlin")

val rustTarget = file("../rust/target/debug")

tasks.test {
    useJUnitPlatform()
    systemProperty("jna.library.path", rustTarget.absolutePath)
}
