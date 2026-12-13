#!/usr/bin/env bash
# Builds the Rust core for the Android app (dev variant, ADR 0036):
#  1. the Kotlin bindings, into core/target/kotlin (read by :core-bridge);
#  2. libfirl_ffi.so for phones (arm64-v8a) and the emulator (x86_64), into
#     app/app/src/dev/jniLibs.
# Needs: the Android NDK (ANDROID_NDK_HOME, or Android Studio's), cargo-ndk,
# and `rustup target add aarch64-linux-android x86_64-linux-android`.
# FIRL_ANDROID_TARGETS="arm64-v8a" builds only for phones (faster).
set -euo pipefail
cd "$(dirname "$0")/../core"

cargo build -p firl-ffi --features dev
case "$(uname)" in Darwin) ext=dylib ;; *) ext=so ;; esac
rm -rf target/kotlin
cargo run -q -p firl-ffi --features dev,bindgen --bin uniffi-bindgen -- \
  generate --library "target/debug/libfirl_ffi.$ext" --language kotlin --no-format --out-dir target/kotlin

if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  for sdk in "${ANDROID_HOME:-}" "$HOME/Library/Android/sdk" "$HOME/Android/Sdk"; do
    if [ -n "$sdk" ] && [ -d "$sdk/ndk" ]; then
      ANDROID_NDK_HOME="$sdk/ndk/$(ls "$sdk/ndk" | sort -V | tail -1)"
      export ANDROID_NDK_HOME
      break
    fi
  done
fi
: "${ANDROID_NDK_HOME:?no Android NDK: install it in Android Studio (SDK Manager > SDK Tools > NDK) or set ANDROID_NDK_HOME}"

targets=()
for t in ${FIRL_ANDROID_TARGETS:-arm64-v8a x86_64}; do targets+=(-t "$t"); done
out=../app/app/src/dev/jniLibs
rm -rf "$out"
# Symbols stripped: the library is about a fifth of the size.
CARGO_PROFILE_RELEASE_STRIP=symbols cargo ndk "${targets[@]}" --platform 28 -o "$out" build -p firl-ffi --features dev --release
ls -l "$out"/*/
