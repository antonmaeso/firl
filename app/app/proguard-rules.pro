# R8 for release builds (K152, docs/running.md §5 "A build for friends").
# Shrinking only: unused code (DevCodeCalls, the code screen's leftovers)
# goes, names stay, so stack traces in the debug log stay readable and
# scripts/check-release-apk.sh still finds what it looks for. firl is open
# source: renaming hides nothing.
-dontobfuscate

# The core's bindings (UniFFI over JNA): JNA finds native functions by the
# names of UniffiLib's methods, reads RustBuffer's fields by name, and calls
# back into Kotlin through Callback methods. None of that is visible to R8.
-keep class uniffi.** { *; }
-keep class * implements uniffi.** { *; }
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure { <fields>; }
# JNA's desktop parts, never used on Android.
-dontwarn java.awt.**
-dontwarn com.sun.jna.**

# What scripts/check-release-apk.sh looks for to know it isn't blind: kept
# as classes, so R8 can't merge them into others.
-keep class dev.firl.app.HardwarePhoneOpener
-keep class dev.firl.domain.FirlMessenger
