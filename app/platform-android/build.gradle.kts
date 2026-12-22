// Android implementations of :platform-api.
plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "dev.firl.platform.android"
    // Compose 1.13 needs API 37.1 or later to compile against.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    defaultConfig { minSdk = 28 }
    // The app's flavours (ADR 0070): only `dev` has NFC (src/dev: the code,
    // the permission and the card service); `hardware`, the release one,
    // meets over Bluetooth only (ADR 0068 point 13).
    flavorDimensions += "keys"
    productFlavors {
        create("dev") { dimension = "keys" }
        create("hardware") { dimension = "keys" }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions { unitTests.all { it.useJUnitPlatform() } }
}

dependencies {
    api(project(":platform-api"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.runtime)
    implementation(libs.activity.compose)
    testImplementation(libs.kotlin.test)
    testImplementation(libs.junit5)
    testRuntimeOnly(libs.junit5.launcher)
}
