#!/usr/bin/env bash
# End-to-end tests on real phones, split by how many phones they need
# (docs/testing.md):
#
#   scripts/e2e.sh --phones 1   # Maestro flows (e2e/one-phone/) on the main test phone
#                               # (the Samsung, scripts/main-phone.sh); other people are
#                               # terminal phones on this computer
#   scripts/e2e.sh --phones 2   # scripts/phone-tests.py on two phones (not the main one)
#   scripts/e2e.sh              # both, one after the other
#
# Anything after `--` goes to the tests themselves, e.g.
# `scripts/e2e.sh --phones 2 -- --all`. Both delete or set aside firl dev's
# data on the phones they use (see each script).
set -uo pipefail
cd "$(dirname "$0")/.."
phones=all rest=()
while [ $# -gt 0 ]; do
  case "$1" in
    --phones) phones=$2; shift ;;
    --) shift; rest=("$@"); break ;;
    -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
  shift
done
status=0
if [ "$phones" = 1 ] || [ "$phones" = all ]; then
  echo "═══ one phone"
  scripts/maestro-tests.sh "${rest[@]+"${rest[@]}"}" || status=1
fi
if [ "$phones" = 2 ] || [ "$phones" = all ]; then
  echo "═══ two phones"
  python3 scripts/phone-tests.py "${rest[@]+"${rest[@]}"}" || status=1
fi
exit $status
