plugins {
    // Downloads the Java 21 that build.gradle.kts asks for, if this computer
    // doesn't have it.
    id("org.gradle.toolchains.foojay-resolver-convention") version "1.0.0"
}

rootProject.name = "s1-jvm-check"
