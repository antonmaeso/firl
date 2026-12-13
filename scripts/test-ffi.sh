#!/usr/bin/env bash
# Builds firl-ffi, writes its Kotlin files and runs the Kotlin tests on this
# computer. FIRL_TEST_RELAY=http://<pi>:3340 also chats through that relay.
set -euo pipefail
cd "$(dirname "$0")/../core"

cargo build -p firl-ffi --features dev
case "$(uname)" in Darwin) ext=dylib ;; *) ext=so ;; esac
rm -rf target/kotlin
cargo run -q -p firl-ffi --features dev,bindgen --bin uniffi-bindgen -- \
  generate --library "target/debug/libfirl_ffi.$ext" --language kotlin --no-format --out-dir target/kotlin
gradle --project-dir crates/firl-ffi/kotlin-tests --console=plain test
