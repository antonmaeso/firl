// Plain-Kotlin models and the app's one way into the core (PLAN.md 17.5).
plugins {
    alias(libs.plugins.kotlin.jvm)
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

dependencies {
    implementation(project(":core-bridge"))
    api(libs.coroutines.core)
    // The release core's bindings come from :core-bridge for compiling only
    // (ADR 0070); the tests run against them too (no native code is called).
    compileOnly(project(":core-bridge", "releaseBindingsElements"))
    testImplementation(project(":core-bridge", "releaseBindingsElements"))
    testRuntimeOnly(libs.jna)
    testImplementation(libs.kotlin.test)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.junit5)
    testRuntimeOnly(libs.junit5.launcher)
}

tasks.test { useJUnitPlatform() }
