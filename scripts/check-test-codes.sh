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

target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')

cargo build --release -p firl-cli
if grep -qaE "testcode|TEST BUILD" "$target/release/firl"; then
  echo "✗ the release firl contains test codes"; exit 1
fi

# The app's library without `dev`: no software-key phones, no pasted codes,
# no test relay or direct addresses, no clock moved on (ADR 0035, 0063; every dev-only item of
# firl-ffi's API, as UniFFI names its symbols).
cargo build --release -p firl-ffi
# The dev-only test relay (ADR 0040) and the software signer too; the app's
# release APK gets the same check (scripts/check-release-apk.sh). Not the
# relays' host names: iroh's own list of n0's relays is data in every
# library that sets a relay (`RelayMode::relay_map`), never used, since
# firl-net-iroh only ever passes its own relay or none.
release_open='fn_constructor_firlnode_open([^a-z_]|$)'
dev_only='firlnode_(mail_monitor|open_dev|meet_code|whose_code|meet|local_address|reach_directly|move_clock_on|clock_ahead_hours|set_vouches_needed|vouches_needed)([^a-z_]|$)|func_public_test_relay|SoftwareSigner|dev_clock|dev_vouches'
found=0
for lib in "$target/release/libfirl_ffi.so" "$target/release/libfirl_ffi.dylib"; do
  [ -f "$lib" ] || continue
  found=1
  if grep -qaE "$dev_only" "$lib"; then
    echo "✗ $lib contains dev-only calls, test relays or the software signer"; exit 1
  fi
  grep -qa "create_chat" "$lib" || { echo "✗ $lib: can't find its calls, so this check is blind"; exit 1; }
  # Its one way to open a phone: with a hardware key (ADR 0060).
  grep -qaE "$release_open" "$lib" || { echo "✗ $lib has no hardware-key constructor (open)"; exit 1; }
done
[ "$found" = 1 ] || { echo "✗ no release libfirl_ffi in $target/release, so this check is blind"; exit 1; }
echo "✓ release builds have no hour-long test codes and no dev-only calls"
