#!/usr/bin/env bash
# Builds the Rust core for the Android app's two flavours (ADR 0036, 0070):
#  1. the Kotlin bindings: of the core without `dev` into core/target/kotlin-release
#     (what :core-bridge and :domain are built against, and the `hardware`
#     flavour packages), of the dev core into core/target/kotlin (the `dev`
#     flavour's; also scripts/test-ffi.sh's);
#  2. libfirl_ffi.so for phones (arm64-v8a) and the emulator (x86_64): the dev
#     core into app/app/src/dev/jniLibs, the core without `dev` into
#     app/app/src/hardware/jniLibs.
# Needs: the Android NDK (ANDROID_NDK_HOME, or Android Studio's), cargo-ndk,
# and `rustup target add aarch64-linux-android x86_64-linux-android`.
# FIRL_ANDROID_TARGETS="arm64-v8a" builds only for phones (faster).
# FIRL_ANDROID_FLAVOURS="dev" builds only the dev core for phones (faster;
# the bindings of both are always written).
set -euo pipefail
cd "$(dirname "$0")/../core"

case "$(uname)" in Darwin) ext=dylib ;; *) ext=so ;; esac
# The tool first: building it builds the library with other features.
cargo build -q -p firl-ffi --features dev,bindgen --bin uniffi-bindgen
bindgen() { # library features, output folder
  cargo build -p firl-ffi ${1:+--features "$1"}
  rm -rf "$2"
  target/debug/uniffi-bindgen generate --library "target/debug/libfirl_ffi.$ext" \
    --language kotlin --no-format --out-dir "$2"
}
bindgen "" target/kotlin-release
# The dev one last: :core-bridge's tests load target/debug's library.
bindgen dev target/kotlin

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
for flavour in ${FIRL_ANDROID_FLAVOURS:-dev hardware}; do
  case "$flavour" in
    dev) features=(--features dev) ;;
    hardware) features=() ;; # never `dev`: the release core (ADR 0070)
    *) echo "unknown flavour $flavour (dev or hardware)"; exit 1 ;;
  esac
  out=../app/app/src/$flavour/jniLibs
  rm -rf "$out"
  # Symbols stripped: about a third smaller.
  CARGO_PROFILE_RELEASE_STRIP=symbols cargo ndk "${targets[@]}" --platform 28 -o "$out" \
    build -p firl-ffi ${features[@]+"${features[@]}"} --release
  ls -l "$out"/*/
done
