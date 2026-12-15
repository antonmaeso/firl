// One feature: screens + view models (PLAN.md 17.5). May use :domain,
// :designsystem and :platform-api only; never another feature.
plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "dev.firl.feature.meet"
    // Compose 1.13 needs API 37.1 or later to compile against.
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    defaultConfig { minSdk = 28 }
    // The app's flavours (ADR 0070): only `dev` has the screen for meeting by
    // code (src/dev); `hardware`, the release one, has an empty one.
    flavorDimensions += "keys"
    productFlavors {
        create("dev") { dimension = "keys" }
        create("hardware") { dimension = "keys" }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    testOptions {
        unitTests.isReturnDefaultValues = true
        unitTests.all { it.useJUnitPlatform() }
    }
}

dependencies {
    implementation(project(":domain"))
    implementation(project(":designsystem"))
    implementation(project(":platform-api"))
    implementation(platform(libs.compose.bom))
    implementation(libs.lifecycle.viewmodel)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.lifecycle.runtime.compose)
    testImplementation(project(":testing"))
    testImplementation(libs.kotlin.test)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.junit5)
    testRuntimeOnly(libs.junit5.launcher)
}
