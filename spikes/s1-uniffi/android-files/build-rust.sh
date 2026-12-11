#!/usr/bin/env bash
# Builds the Rust library for Android phones and regenerates the Kotlin bindings,
# then copies both into the Android Studio project given as $1.
# Usage: ./build-rust.sh ~/AndroidStudioProjects/FirlSpike
set -euo pipefail
APP="${1:?usage: build-rust.sh <path to Android Studio project>}"
HERE="$(cd "$(dirname "$0")/.." && pwd)"

cd "$HERE/rust"
# arm64-v8a = real phones. Add "-t x86_64" if you also want the emulator on Intel.
cargo ndk -t arm64-v8a -o "$APP/app/src/main/jniLibs" build --release

cargo run -q --bin uniffi-bindgen -- generate \
  --library "$APP/app/src/main/jniLibs/arm64-v8a/libfirl_spike.so" \
  --language kotlin --no-format \
  --out-dir "$APP/app/src/main/java"

echo "Done: .so in app/src/main/jniLibs, Kotlin in app/src/main/java/uniffi/firl_spike"
