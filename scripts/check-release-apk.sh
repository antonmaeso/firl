#!/usr/bin/env bash
# A release APK must hold nothing dev-only (ADR 0070, CLAUDE.md "Security
# rules"), and must keep its data off backups:
#  - its libfirl_ffi.so: no dev-only call of firl-ffi (software-key phones,
#    pasted codes, the test relay, direct addresses), as UniFFI names them,
#    no test relay address, no software signer; but the hardware-key
#    constructor (`open`, ADR 0060), its only way to open a phone;
#  - its code (classes*.dex): not the dev opener, not the dev bindings, not the
#    test relay, not the screen for meeting by code, not NFC, not the recovery
#    test with two friends, its demo or its software key (ADR 0069); but the
#    release opener and the recovery setup;
#  - its merged manifest: backups off, data-extraction rules set, not debuggable,
#    no camera and no NFC (QR scanning and NFC are dev only, ADR 0068 points 12, 13).
# Each dev marker must be found in the dev APK, so the check can't go blind
# when something is renamed.
# With --release-cert SHA256 (a build for friends, K151), also: the release
# APK is signed with that certificate only (apksigner's SHA-256 digest, hex),
# and not with a debug key.
# Usage: scripts/check-release-apk.sh [--release-cert SHA256] RELEASE_APK DEV_APK
# Needs: unzip, and aapt2 (Android SDK build-tools; ANDROID_HOME); apksigner
# too with --release-cert.
set -euo pipefail
want_cert=
if [ "${1:-}" = --release-cert ]; then
  want_cert=$(tr 'A-F' 'a-f' <<<"${2:-}" | tr -d ': ')
  [[ "$want_cert" =~ ^[0-9a-f]{64}$ ]] || { echo "✗ --release-cert needs the certificate's SHA-256, 64 hex digits (got '${2:-}')"; exit 1; }
  shift 2
fi
release=${1:?usage: $0 [--release-cert SHA256] RELEASE_APK DEV_APK}
dev=${2:?usage: $0 RELEASE_APK DEV_APK}
for apk in "$release" "$dev"; do [ -f "$apk" ] || { echo "✗ no APK at $apk"; exit 1; }; done

fail=0
bad() { echo "✗ $*"; fail=1; }

# The same as scripts/check-test-codes.sh looks for in the desktop library:
# the dev-only calls, and the call that gives the test relay (ADR 0040).
# Not the relays' host names: iroh's own list of them is data in every
# build's library, never used (see check-test-codes.sh).
lib_dev='firlnode_(mail_monitor|open_dev|meet_code|whose_code|meet|local_address|reach_directly|move_clock_on|clock_ahead_hours|set_vouches_needed|vouches_needed)([^a-z_]|$)|func_public_test_relay|dev_clock|dev_vouches'
# Always in a release library: its one way to open a phone (ADR 0060).
lib_release='fn_constructor_firlnode_open([^a-z_]|$)'
# Never in a release library; the dev one may not hold it either, once optimised.
lib_never='SoftwareSigner'
# Kotlin: the dev opener, the dev bindings' calls, the code screen's texts.
dex_dev=(
  'dev/firl/app/DevPhoneOpener'
  'uniffi_firl_ffi_fn_constructor_firlnode_open_dev'
  'uniffi_firl_ffi_fn_method_firlnode_meet_code'
  'uniffi_firl_ffi_fn_method_firlnode_reach_directly'
  'uniffi_firl_ffi_fn_func_public_test_relay'
  'paste their code'
  'Copy my code'
  'Test with 2 friends'
  'a fake phone. Nothing is recovered'
  'e2e-owner-key'
  'e2e-touch'
  'com/journeyapps/barcodescanner'
  'dev/firl/platform/android/TouchCardService'
)

libs() { unzip -Z1 "$1" | grep -E '^lib/[^/]+/libfirl_ffi\.so$' || true; }
dex() { unzip -p "$1" 'classes*.dex'; }
# Each part is unpacked to a file and searched there: `unzip | grep -q` fails
# under pipefail when grep stops reading early (SIGPIPE), which looked like a
# finding (phone run 2026-12-15).
so_file=$(mktemp); release_dex=$(mktemp); dev_dex=$(mktemp)
trap 'rm -f "$so_file" "$release_dex" "$dev_dex"' EXIT

# The library, for every phone type in the APK.
[ -n "$(libs "$release")" ] || bad "$release holds no libfirl_ffi.so"
for so in $(libs "$release"); do
  unzip -p "$release" "$so" >"$so_file"
  if grep -qaE "$lib_dev" "$so_file"; then bad "release $so has dev-only calls or test relays"; fi
  if grep -qaF "$lib_never" "$so_file"; then bad "release $so has the software signer"; fi
  grep -qa "create_chat" "$so_file" || bad "release $so: can't find its calls, so this check is blind"
  grep -qaE "$lib_release" "$so_file" || bad "release $so has no hardware-key constructor (open)"
done
for so in $(libs "$dev"); do
  unzip -p "$dev" "$so" >"$so_file"
  for marker in open_dev meet_code public_test_relay; do
    grep -qaE "$marker" "$so_file" || bad "dev $so lacks '$marker': update this check"
  done
done

# The code.
dex "$release" >"$release_dex"
dex "$dev" >"$dev_dex"
grep -qa 'dev/firl/domain/FirlMessenger' "$release_dex" || bad "release: can't read its code, so this check is blind"
# The release opener, with hardware keys (ADR 0060).
grep -qaF 'Make the words' "$release_dex" || bad "release code lacks the recovery setup (ADR 0069)"
grep -qaF 'dev/firl/app/HardwarePhoneOpener' "$release_dex" || bad "release code lacks its opener (HardwarePhoneOpener)"
# 🔒 Words and friends is the only recovery (ADR 0069, point 8): no build offers friends vouching without words.
for dex in "$release_dex" "$dev_dex"; do
  if grep -qaF 'this is the new phone of' "$dex"; then bad "the app offers recovery without the words ($dex)"; fi
done
for marker in "${dex_dev[@]}"; do
  if grep -qaF "$marker" "$release_dex"; then bad "release code holds '$marker'"; fi
  grep -qaF "$marker" "$dev_dex" || bad "dev code lacks '$marker': update this check"
done

# The merged manifest.
aapt2=${AAPT2:-}
if [ -z "$aapt2" ]; then
  sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
  [ -n "$sdk" ] && aapt2=$(ls "$sdk"/build-tools/*/aapt2 2>/dev/null | sort -V | tail -1)
fi
[ -n "$aapt2" ] && [ -x "$aapt2" ] || { echo "✗ no aapt2: set ANDROID_HOME or AAPT2"; exit 1; }
manifest=$("$aapt2" dump xmltree --file AndroidManifest.xml "$release")
attr() { grep -E "android:$1\(" <<<"$manifest" || true; }
[[ "$(attr allowBackup)" =~ =(false|0x0)$|\(type\ 0x12\)0x0$ ]] || bad "release manifest: allowBackup isn't false: $(attr allowBackup)"
[[ "$(attr fullBackupContent)" =~ =(false|0x0)$|\(type\ 0x12\)0x0$ ]] || bad "release manifest: fullBackupContent isn't false: $(attr fullBackupContent)"
[ -n "$(attr dataExtractionRules)" ] || bad "release manifest: no dataExtractionRules"
if [[ "$(attr debuggable)" =~ =(true|0xffffffff)$|\(type\ 0x12\)0xffffffff$ ]]; then bad "release manifest: debuggable"; fi
# No camera and no NFC: both are dev only (ADR 0068 points 12 and 13); the dev APK must ask for them, so the check can't go blind.
dev_manifest=$("$aapt2" dump xmltree --file AndroidManifest.xml "$dev")
grep -qE 'android.permission.NFC|HOST_APDU_SERVICE' <<<"$manifest" && bad "release manifest: uses NFC (dev only)"
grep -q 'android.permission.NFC' <<<"$dev_manifest" || bad "dev manifest: no NFC permission (the check went blind)"
grep -q 'android.permission.CAMERA' <<<"$manifest" && bad "release manifest: asks for the camera (QR scanning is dev only)"
grep -q 'android.permission.CAMERA' <<<"$dev_manifest" || bad "dev manifest: no camera permission (the check went blind)"

# The signature (a build for friends).
if [ -n "$want_cert" ]; then
  apksigner=${APKSIGNER:-}
  if [ -z "$apksigner" ]; then
    sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
    [ -n "$sdk" ] && apksigner=$(ls "$sdk"/build-tools/*/apksigner 2>/dev/null | sort -V | tail -1)
  fi
  [ -n "$apksigner" ] && [ -x "$apksigner" ] || { echo "✗ no apksigner: set ANDROID_HOME or APKSIGNER"; exit 1; }
  if ! signers=$("$apksigner" verify --print-certs "$release" 2>&1); then
    bad "release APK: the signature doesn't verify"
  fi
  certs=$(grep -E 'certificate SHA-256 digest:' <<<"$signers" | awk '{print $NF}' | sort -u)
  [ "$certs" = "$want_cert" ] || bad "release APK: signed by '${certs//$'\n'/, }', not only by the release certificate $want_cert"
  if grep -qi 'CN=Android Debug' <<<"$signers"; then bad "release APK: signed with a debug key"; fi
fi

if [ "$fail" = 1 ]; then exit 1; fi
echo "✓ $release: no dev-only calls, code or screens; backups off${want_cert:+; signed with the release key}"
