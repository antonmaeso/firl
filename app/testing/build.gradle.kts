// Test helpers shared by the feature modules' tests: a fake phone and a
// main dispatcher for view models. Only ever a test dependency.
plugins {
    alias(libs.plugins.kotlin.jvm)
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

dependencies {
    api(project(":domain"))
    api(project(":platform-api"))
    api(libs.coroutines.test)
    api(libs.junit5)
}
