// The module rules of PLAN.md 17.5/17.6, checked on the sources with
// Konsist. Run alone with `./gradlew konsistTest`.
plugins {
    alias(libs.plugins.kotlin.jvm)
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

dependencies {
    testImplementation(libs.konsist)
    testImplementation(libs.kotlin.test)
    testImplementation(libs.junit5)
    testRuntimeOnly(libs.junit5.launcher)
}

tasks.test {
    useJUnitPlatform()
    // Konsist reads the sources: rerun when any of them changes.
    inputs.files(fileTree(rootDir) { include("**/src/**/*.kt", "**/build.gradle.kts"); exclude("**/build/**") })
}
