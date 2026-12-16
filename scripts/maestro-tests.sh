#!/usr/bin/env bash
# Runs the Maestro flows in e2e/ on one phone or emulator with the dev build
# installed (roadmap 3.4). Before each flow, firl dev starts from nothing:
# its data is cleared (`pm clear`) and it is told to use software keys
# (`e2e-software-keys`, DevVariant.kt), so no fingerprint is needed and the
# Keystore keys of a firl on the phone are left alone.
#
#   scripts/maestro-tests.sh                      # every flow, the only phone connected
#   scripts/maestro-tests.sh --device SERIAL welcome recover
#
# DELETES firl dev's data on the phone. Needs Maestro (docs/running.md) and adb.
# Maestro's analytics are switched off.
set -euo pipefail
cd "$(dirname "$0")/.."
export MAESTRO_CLI_NO_ANALYTICS=1 MAESTRO_CLI_ANALYSIS_NOTIFICATION_DISABLED=true
APP=dev.firl.dev

device="" flows=()
while [ $# -gt 0 ]; do
  case "$1" in
    --device) device=$2; shift ;;
    -h|--help) sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) flows+=("e2e/${1%.yaml}.yaml") ;;
  esac
  shift
done
[ ${#flows[@]} -gt 0 ] || flows=(e2e/*.yaml)

adb=$(command -v adb || echo "${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb")
if [ -z "$device" ]; then
  found=$("$adb" devices | awk 'NR > 1 && $2 == "device" {print $1}')
  [ "$(wc -w <<<"$found" | tr -d ' ')" = 1 ] || { echo "✗ not one phone connected: choose one with --device" >&2; exit 2; }
  device=$found
fi
command -v maestro >/dev/null || { echo "✗ no maestro: see docs/running.md" >&2; exit 1; }

failed=()
for flow in "${flows[@]}"; do
  [ -f "$flow" ] || { echo "✗ no flow $flow" >&2; exit 2; }
  "$adb" -s "$device" shell pm clear "$APP" >/dev/null
  "$adb" -s "$device" shell pm grant "$APP" android.permission.POST_NOTIFICATIONS 2>/dev/null || true
  "$adb" -s "$device" shell run-as "$APP" sh -c "'mkdir -p files/phone && touch files/phone/e2e-software-keys'"
  echo "── $(basename "$flow" .yaml)"
  if ! maestro --device "$device" test "$flow"; then failed+=("$(basename "$flow" .yaml)"); fi
done
"$adb" -s "$device" shell am force-stop "$APP"
if [ ${#failed[@]} -gt 0 ]; then echo "✗ failed: ${failed[*]}"; exit 1; fi
echo "✓ ${#flows[@]} flows passed"
