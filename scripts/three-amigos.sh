#!/usr/bin/env bash
# Three Amigos recovery (ADR 0063), tested in one command.
#
#   scripts/three-amigos.sh            # no phone: in-memory phones, then six phones over real
#                                      # connections and a local directory (a few minutes)
#   scripts/three-amigos.sh --phone    # one real phone (the main test phone): the computer plays
#                                      # the three friends (terminal phones), see
#                                      # e2e/one-phone/three-amigos.yaml. DELETES firl dev's data on it.
#   scripts/three-amigos.sh --phone --one   # the same with ONE friend: the dev setting
#                                      # "Friends needed to vouch" set to 1 (ADR 0066)
#
# Days pass in seconds: every phone's clock is moved on together (a dev-only
# setting); the 48-hour rule itself never changes. Dev builds can also lower
# how many friends must vouch (1 or 2; every phone in a test the same);
# release builds always need a majority of the chosen friends, at least 3.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
  "")
    cd core
    echo "── in-memory phones"
    cargo nextest run -p firl-node --features firl-node/dev --test amigos --test dev_vouches
    echo "── six phones over real connections and a local directory"
    cargo nextest run -p firl-node --features firl-node/dev,firl-node/host --test iroh three_amigos
    ;;
  --phone)
    (cd core && cargo build --release -p firl-cli)
    if [ "${2:-}" = "--one" ]; then
      scripts/maestro-tests.sh three-amigos-one-friend
    else
      scripts/maestro-tests.sh three-amigos
    fi
    ;;
  -h|--help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//' ;;
  *) echo "usage: scripts/three-amigos.sh [--phone [--one]]" >&2; exit 2 ;;
esac
