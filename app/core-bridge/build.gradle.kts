// The Kotlin side of firl-ffi: the generated UniFFI bindings (written by
// scripts/build-android.sh into core/target/kotlin, not committed, ADR 0035)
// and the core's events as a Flow. Plain Kotlin: no Android imports.
plugins {
    alias(libs.plugins.kotlin.jvm)
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

val core = projectDir.resolve("../../core/target")
sourceSets["main"].kotlin.srcDir(core.resolve("kotlin"))

dependencies {
    api(libs.coroutines.core)
    // The app packages JNA's Android build (jna@aar); tests use the desktop one.
    compileOnly(libs.jna)
    testImplementation(libs.jna)
    testImplementation(libs.kotlin.test)
    testImplementation(libs.junit5)
    testRuntimeOnly(libs.junit5.launcher)
}

tasks.test {
    useJUnitPlatform()
    // The core built for this computer (scripts/build-android.sh builds it).
    systemProperty("jna.library.path", core.resolve("debug").absolutePath)
    inputs.files(fileTree(core.resolve("debug")) { include("libfirl_ffi.*") })
}
