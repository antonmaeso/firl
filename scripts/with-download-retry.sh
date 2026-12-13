#!/usr/bin/env bash
# Runs a command (a Gradle build) and runs it again, after 15 s and then
# 45 s, only if it failed while downloading (a busy Maven server, HTTP 429,
# a dropped connection). Any other failure fails at once. A retry adds
# --refresh-dependencies: Gradle remembers a failed lookup for a day, even
# in a cache restored on CI, and would otherwise fail the same way.
# Usage: scripts/with-download-retry.sh ./gradlew test
set -uo pipefail
extra=()
for wait in 15 45 0; do
  log=$(mktemp)
  "$@" ${extra[@]+"${extra[@]}"} 2>&1 | tee "$log"
  status=${PIPESTATUS[0]}
  [ "$status" = 0 ] && { rm -f "$log"; exit 0; }
  if [ "$wait" = 0 ] || ! grep -qE "Could not (resolve|GET|HEAD|download)|could not resolve plugin artifact|status code 429|Too Many Requests|Read timed out|Connection reset" "$log"; then
    rm -f "$log"
    exit "$status"
  fi
  rm -f "$log"
  echo "Download failed; trying again in ${wait} s, looking everything up afresh."
  extra=(--refresh-dependencies)
  sleep "$wait"
done
