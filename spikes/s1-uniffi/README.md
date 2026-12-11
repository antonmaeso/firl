# Spike S1: Rust inside an Android app (UniFFI)

**Question:** can Kotlin/Compose call the Rust core, with async calls that do
not freeze the UI and Rust errors that become Kotlin exceptions?

**Status:** bridge proven on desktop JVM (4/4 Kotlin tests). Phone run: pending.

Spikes are throwaway code. They are not part of `core/` and are not held to
module rules. When the spike is done, record the answer in ROADMAP.md.

## What's here

| Path | What |
|---|---|
| `rust/` | Tiny crate `firl-spike-s1`: `hello`, async `slow_hello` (Tokio), `checked_name` (errors), `Counter` (object with state), plus the `uniffi-bindgen` binary |
| `jvm-check/` | Gradle Kotlin/JVM project that runs the generated bindings against the Rust library on your computer, with no phone needed |
| `android-files/MainActivity.kt` | The Compose screen to drop into a fresh Android Studio project |
| `android-files/build-rust.sh` | Builds the `.so` for phones and writes the Kotlin bindings into the app |

## 1. Check the bridge on your computer (Mac or Linux)

```bash
cd spikes/s1-uniffi/rust
cargo test
cargo build
cargo run --bin uniffi-bindgen -- generate --library target/debug/libfirl_spike.dylib --language kotlin --no-format --out-dir ../generated-kotlin
cd ../jvm-check
gradle test
```

On Linux, use `libfirl_spike.so` instead of `.dylib`. The `jvm-check` build
reads the library from `../rust/target/debug`.

## 2. Run it on a phone

1. In Android Studio: **New Project → Empty Activity**, name `FirlSpike`,
   package `dev.firl.spike`, minimum SDK 28, Kotlin DSL. Use whatever AGP and
   Compose versions Android Studio picks; they are current.
2. In `app/build.gradle.kts`, add to `dependencies { }`:
   ```kotlin
   implementation("net.java.dev.jna:jna:5.19.1@aar")
   implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
   ```
3. Replace `app/src/main/java/dev/firl/spike/MainActivity.kt` with
   `android-files/MainActivity.kt`.
4. Build Rust for the phone and generate bindings:
   ```bash
   ./spikes/s1-uniffi/android-files/build-rust.sh ~/AndroidStudioProjects/FirlSpike
   ```
5. Plug in the phone (USB debugging on) and press **Run**.

## Pass criteria

- [ ] App starts and shows "Hello phone, from Rust 🦀"
- [ ] "Async hello": spinner keeps spinning for 2 s, then the text changes (UI never freezes)
- [ ] "Trigger Rust error" shows `Caught: …Empty…`
- [ ] Counter goes up by one per tap
- [ ] Release APK size noted: ____ MB (the `.so` alone: ____ MB)

## Findings

_(fill in after running on the phone)_
