#!/usr/bin/env bash
# Hour-long meeting codes must never reach a release build (ADR 0034):
# a release build with them must not compile, and one without them must not
# contain them.
set -euo pipefail
cd "$(dirname "$0")/../core"

for crate in firl-node firl-cli; do
  if out=$(cargo check --release -p "$crate" --features test-codes 2>&1); then
    echo "✗ $crate compiles in release with test-codes"; exit 1
  fi
  if ! grep -q "can't be in a release build" <<<"$out"; then
    echo "✗ $crate failed to compile for another reason:"; echo "$out" | tail -20; exit 1
  fi
done

cargo build --release -p firl-cli
if grep -qaE "testcode|TEST BUILD" target/release/firl; then
  echo "✗ the release firl contains test codes"; exit 1
fi
echo "✓ release builds have no hour-long test codes"
