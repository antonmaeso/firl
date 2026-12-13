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
kt=crates/firl-ffi/kotlin-tests

# Downloads (the Kotlin plugin, test libraries) are tried again when the
# server is busy or the network drops; a real build error fails at once.
for wait in 15 45 0; do
  if out=$(gradle --project-dir "$kt" --console=plain testClasses 2>&1); then
    break
  fi
  echo "$out"
  if [ "$wait" = 0 ] || ! grep -qE "Could not (resolve|GET|HEAD|download)|status code 429|Too Many Requests|timed out" <<<"$out"; then
    exit 1
  fi
  echo "Download failed; trying again in ${wait} s."
  sleep "$wait"
done
gradle --project-dir "$kt" --console=plain test
