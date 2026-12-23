#!/usr/bin/env bash
# Runs the Maestro flows in e2e/one-phone/ on one phone or emulator with the
# dev build installed (roadmap 3.4). Which phone: --device, else
# $FIRL_MAIN_PHONE, else the only one connected, else the Samsung among them
# (the main test phone for one-phone tests). Before each flow, firl dev starts from nothing:
# its data is cleared (`pm clear`) and it is told to use software keys
# (`e2e-software-keys`, DevVariant.kt), so no fingerprint is needed and the
# Keystore keys of a firl on the phone are left alone.
#
#   scripts/maestro-tests.sh                      # every flow, on the main test phone
#   scripts/maestro-tests.sh --device SERIAL welcome recover
#
# Flows tagged `two-people` meet terminal phones (`firl`, built with
# `cd core && cargo build --release -p firl-cli`) through
# scripts/maestro-peer.py, which this starts on 127.0.0.1; without `firl`
# they are skipped. Each flow gets new terminal phones. Flows tagged
# `bluetooth` switch Bluetooth on (put back at the end) and are skipped on a
# phone without Bluetooth LE. Flows tagged `by-touch` meet by touch, with files
# in place of the radio (FileTouch.kt). The others get the Bluetooth permissions granted.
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
    -h|--help) sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) flows+=("e2e/one-phone/${1%.yaml}.yaml") ;;
  esac
  shift
done
[ ${#flows[@]} -gt 0 ] || flows=(e2e/one-phone/*.yaml)

adb=$(command -v adb || echo "${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb")
device=$(scripts/main-phone.sh "${device:-}") || exit 2
echo "On $("$adb" -s "$device" shell getprop ro.product.model | tr -d '\r') ($device)."
command -v maestro >/dev/null || { echo "✗ no maestro: see docs/running.md" >&2; exit 1; }

port=${MAESTRO_PEER_PORT:-7357}
peer="" peer_said=$(mktemp)
if [ -x core/target/release/firl ]; then
  python3 scripts/maestro-peer.py --device "$device" --adb "$adb" --port "$port" >/dev/null 2>"$peer_said" &
  peer=$!
  for _ in $(seq 50); do curl -fs "http://127.0.0.1:$port/stop" >/dev/null 2>&1 && break; sleep 0.2; done
fi

# Meeting over Bluetooth (ADR 0068): flows tagged `bluetooth` need it on, and
# Bluetooth LE; the phone's own setting is put back at the end.
features=$("$adb" -s "$device" shell pm list features | tr -d '\r')
bluetooth_was=$("$adb" -s "$device" shell settings get global bluetooth_on | tr -d '\r')
bluetooth() { "$adb" -s "$device" shell cmd bluetooth_manager "$1" >/dev/null 2>&1 || "$adb" -s "$device" shell svc bluetooth "$1" >/dev/null 2>&1 || true; }
put_back() {
  [ -z "$peer" ] || kill "$peer" 2>/dev/null || true
  rm -f "$peer_said"
  if [ "$bluetooth_was" = 0 ]; then bluetooth disable; elif [ "$bluetooth_was" = 1 ]; then bluetooth enable; fi
}
trap put_back EXIT

failed=() skipped=() no_ble=()
for flow in "${flows[@]}"; do
  [ -f "$flow" ] || { echo "✗ no flow $flow" >&2; exit 2; }
  if grep -q "two-people" "$flow"; then
    if [ -z "$peer" ]; then skipped+=("$(basename "$flow" .yaml)"); continue; fi
    curl -fs "http://127.0.0.1:$port/stop" >/dev/null
  fi
  ble=0
  if grep -q "tags: \[.*bluetooth" "$flow"; then
    if ! grep -q "android.hardware.bluetooth_le" <<<"$features"; then no_ble+=("$(basename "$flow" .yaml)"); continue; fi
    ble=1
  fi
  "$adb" -s "$device" shell pm clear "$APP" >/dev/null
  "$adb" -s "$device" shell pm grant "$APP" android.permission.POST_NOTIFICATIONS 2>/dev/null || true
  "$adb" -s "$device" shell run-as "$APP" sh -c "'mkdir -p files/phone && touch files/phone/e2e-software-keys'"
  # Nothing can touch an emulator: these flows swap the touch in files (FileTouch.kt).
  if grep -q "tags: \[.*by-touch" "$flow"; then
    "$adb" -s "$device" shell run-as "$APP" mkdir -p files/phone/e2e-touch
  fi
  if [ $ble = 1 ]; then
    # The flow asks for the permission itself (and picks Bluetooth on a phone with NFC).
    bluetooth enable
  else
    # A phone without NFC meets over Bluetooth: granted, as Android would
    # otherwise ask on every Meet screen.
    for p in BLUETOOTH_SCAN BLUETOOTH_ADVERTISE BLUETOOTH_CONNECT; do
      "$adb" -s "$device" shell pm grant "$APP" "android.permission.$p" 2>/dev/null || true
    done
  fi
  echo "── $(basename "$flow" .yaml)"
  : >"$peer_said"
  if ! maestro --device "$device" test -e "PEER=http://127.0.0.1:$port" "$flow"; then
    failed+=("$(basename "$flow" .yaml)")
    [ ! -s "$peer_said" ] || { echo "What maestro-peer.py said:"; tail -n 200 "$peer_said"; }
    echo "What the screen says (no words or codes):"
    "$adb" -s "$device" exec-out uiautomator dump /dev/tty 2>/dev/null | python3 scripts/screen-texts.py || true
  fi
  echo "PROBE of $(basename "$flow" .yaml):"; tr -d '\000' <"$peer_said" | tail -n 200
done
"$adb" -s "$device" shell am force-stop "$APP"
[ ${#no_ble[@]} = 0 ] || echo "– skipped (no Bluetooth LE on this phone): ${no_ble[*]}"
[ ${#skipped[@]} = 0 ] || echo "– skipped (no terminal client: cd core && cargo build --release -p firl-cli): ${skipped[*]}"
if [ ${#failed[@]} -gt 0 ]; then echo "✗ failed: ${failed[*]}"; exit 1; fi
echo "✓ $(( ${#flows[@]} - ${#skipped[@]} - ${#no_ble[@]} )) flows passed"
