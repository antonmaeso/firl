#!/usr/bin/env bash
# Prints the serial of the phone for one-phone tests: the one given, else
# $FIRL_MAIN_PHONE, else the only phone connected, else the Samsung among
# them (the main test phone). Fails, saying why, if none fits.
#   scripts/main-phone.sh [SERIAL]
set -euo pipefail
adb=$(command -v adb || echo "${ANDROID_HOME:-$HOME/Library/Android/sdk}/platform-tools/adb")
want=${1:-${FIRL_MAIN_PHONE:-}}
found=$("$adb" devices | awk 'NR > 1 && $2 == "device" {print $1}')
if [ -n "$want" ]; then
  grep -qxF "$want" <<<"$found" || { echo "✗ $want isn't connected" >&2; exit 1; }
  echo "$want"; exit 0
fi
[ -n "$found" ] || { echo "✗ no phone connected" >&2; exit 1; }
if [ "$(wc -l <<<"$found" | tr -d ' ')" = 1 ]; then echo "$found"; exit 0; fi
for s in $found; do
  if [ "$("$adb" -s "$s" shell getprop ro.product.manufacturer | tr -d '\r')" = samsung ]; then echo "$s"; exit 0; fi
done
echo "✗ several phones and no Samsung: choose with --device or FIRL_MAIN_PHONE" >&2
exit 1
