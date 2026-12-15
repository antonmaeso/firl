// The Kotlin side of firl-ffi: the core's events as a Flow, over the
// generated UniFFI bindings (written by scripts/build-android.sh, not
// committed, ADR 0035). Plain Kotlin: no Android imports.
//
// Two sets of bindings (ADR 0070): core/target/kotlin-release, from the core
// without `dev`, and core/target/kotlin, from the dev one. This module and
// :domain are built against the release set only (compileOnly, each of
// them), so they can't call a dev-only part. It isn't passed on: each app
// flavour compiles and packages its own set, and a jar of the release set on
// :app's classpath would hide the dev set's extra calls.
plugins {
    `java-library`
    alias(libs.plugins.kotlin.jvm)
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

val core = projectDir.resolve("../../core/target")

// Not part of this module's jar: the app adds the set of its flavour.
val releaseBindings: SourceSet = sourceSets.create("releaseBindings") { kotlin.srcDir(core.resolve("kotlin-release")) }
// Tests run the dev core on this computer (they meet by code): its bindings
// are compiled with them, and win over the release ones.
sourceSets["test"].kotlin.srcDir(core.resolve("kotlin"))

// As a jar: for compiling this module and those using it (the Android app
// takes jars), and for running :domain's tests.
val releaseBindingsJar = tasks.register<Jar>("releaseBindingsJar") {
    archiveClassifier.set("release-bindings")
    from(releaseBindings.output)
}
configurations.consumable("releaseBindingsElements") { outgoing.artifact(releaseBindingsJar) }

dependencies {
    api(libs.coroutines.core)
    compileOnly(files(releaseBindingsJar))
    add(releaseBindings.implementationConfigurationName, libs.coroutines.core)
    add(releaseBindings.compileOnlyConfigurationName, libs.jna)
    // The app packages JNA's Android build (jna@aar); tests use the desktop one.
    compileOnly(libs.jna)
    testImplementation(libs.jna)
    testImplementation(libs.kotlin.test)
    testImplementation(libs.junit5)
    testRuntimeOnly(libs.junit5.launcher)
}

tasks.test {
    useJUnitPlatform()
    // The dev core built for this computer (scripts/build-android.sh builds it).
    systemProperty("jna.library.path", core.resolve("debug").absolutePath)
    inputs.files(fileTree(core.resolve("debug")) { include("libfirl_ffi.*") })
}
