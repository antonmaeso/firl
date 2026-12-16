#!/usr/bin/env bash
# Builds the app from this checkout and installs it on every phone (and
# emulator) adb lists as connected, keeping firl's data on each.
#
#   scripts/deploy-phones.sh              # the dev build ("firl dev")
#   scripts/deploy-phones.sh --release    # the release build ("firl"), not on emulators
#   scripts/deploy-phones.sh --both       # both, side by side
#   scripts/deploy-phones.sh --no-build   # install what was built last
#   scripts/deploy-phones.sh --phones SERIAL...   # only these
#   scripts/deploy-phones.sh --fresh      # uninstall first: DELETES firl's data on each phone
#
# It builds the Rust core first (scripts/build-android.sh), for phones only
# unless an emulator is connected. It runs no tests (quick; CI and
# docs/testing.md do that). Without --fresh it never uninstalls: when a phone
# has the app signed with another key (e.g. a CI build, K42), it says so and
# goes on with the others. scripts/reinstall-phones.command is the one-click
# --fresh.
# Needs what docs/running.md §5 lists (Android SDK and NDK, cargo-ndk, Java).
set -euo pipefail
cd "$(dirname "$0")/.."

dev=1 release=0 build=1 fresh=0 only=()
while [ $# -gt 0 ]; do
  case "$1" in
    --release) dev=0 release=1 ;;
    --both) dev=1 release=1 ;;
    --no-build) build=0 ;;
    --fresh) fresh=1 ;;
    --phones) shift; while [ $# -gt 0 ] && [[ "$1" != --* ]]; do only+=("$1"); shift; done; continue ;;
    -h|--help) sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
  shift
done

adb=$(command -v adb || true)
if [ -z "$adb" ]; then
  for sdk in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$HOME/Library/Android/sdk" "$HOME/Android/Sdk"; do
    [ -n "$sdk" ] && [ -x "$sdk/platform-tools/adb" ] && { adb="$sdk/platform-tools/adb"; break; }
  done
fi
[ -n "$adb" ] || { echo "✗ no adb: put it on PATH or set ANDROID_HOME" >&2; exit 1; }
if [ -z "${JAVA_HOME:-}" ] && [ -x /usr/libexec/java_home ]; then
  JAVA_HOME=$(/usr/libexec/java_home -v 21 2>/dev/null || /usr/libexec/java_home 2>/dev/null || true)
  [ -n "$JAVA_HOME" ] && export JAVA_HOME
fi

# The phones: every "device" adb lists (or the ones asked for).
serials=() skipped=()
while read -r serial state _; do
  [ -n "$serial" ] || continue
  if [ ${#only[@]} -gt 0 ] && [[ ! " ${only[*]} " =~ " $serial " ]]; then continue; fi
  if [ "$state" = device ]; then serials+=("$serial"); else skipped+=("$serial ($state)"); fi
done < <("$adb" devices | tail -n +2)
for s in "${skipped[@]+"${skipped[@]}"}"; do echo "– skipping $s: accept the prompt on the phone, or reconnect it"; done
[ ${#serials[@]} -gt 0 ] || { echo "✗ no phone connected (adb devices lists none as 'device')" >&2; exit 1; }

is_emulator() { [ "$("$adb" -s "$1" shell getprop ro.kernel.qemu 2>/dev/null | tr -d '\r')" = 1 ]; }
name() { "$adb" -s "$1" shell getprop ro.product.model 2>/dev/null | tr -d '\r'; }

dev_apk=app/app/build/outputs/apk/dev/debug/app-dev-debug.apk
release_apk=app/app/build/outputs/apk/hardware/release/app-hardware-release.apk

if [ "$build" = 1 ]; then
  echo "Building $(git rev-parse --short HEAD) ($(git rev-parse --abbrev-ref HEAD))$(git diff --quiet HEAD || echo ', with uncommitted changes')…"
  targets=arm64-v8a
  for s in "${serials[@]}"; do is_emulator "$s" && targets="arm64-v8a x86_64"; done
  flavours=""
  [ "$release" = 0 ] && flavours=dev
  [ "$dev" = 0 ] && flavours=hardware
  FIRL_ANDROID_TARGETS="$targets" FIRL_ANDROID_FLAVOURS="$flavours" scripts/build-android.sh
  tasks=()
  [ "$dev" = 1 ] && tasks+=(assembleDevDebug)
  [ "$release" = 1 ] && tasks+=(assembleHardwareRelease)
  (cd app && ./gradlew --console=plain -q "${tasks[@]}")
fi

failed=0
install() { # serial, apk, what, app id
  [ -f "$2" ] || { echo "  ✗ no $3 APK at $2: build it first (drop --no-build)"; failed=1; return; }
  local out
  if [ "$fresh" = 1 ] && "$adb" -s "$1" shell pm path "$4" >/dev/null 2>&1; then
    "$adb" -s "$1" uninstall "$4" >/dev/null && echo "  – $3 uninstalled (its data is gone)"
  fi
  if out=$("$adb" -s "$1" install -r "$2" 2>&1); then
    echo "  ✓ $3 installed"
  elif [[ "$out" == *INSTALL_FAILED_UPDATE_INCOMPATIBLE* ]]; then
    echo "  ✗ $3: the phone's copy is signed with another key (K42), so it can't be updated."
    echo "    Its data is untouched. Uninstalling it first would delete firl's data on the phone."
    failed=1
  else
    echo "  ✗ $3: $(grep -m1 -E 'Failure|Error|error' <<<"$out" || tail -1 <<<"$out")"
    failed=1
  fi
}
for s in "${serials[@]}"; do
  echo "$(name "$s") ($s):"
  [ "$dev" = 1 ] && install "$s" "$dev_apk" "firl dev" dev.firl.dev
  if [ "$release" = 1 ]; then
    if is_emulator "$s"; then echo "  – firl (release): not on an emulator (it needs hardware keys)"
    else install "$s" "$release_apk" "firl (release)" dev.firl; fi
  fi
done
exit $failed
