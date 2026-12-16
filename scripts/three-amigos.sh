#!/usr/bin/env bash
# Three Amigos recovery (ADR 0063), tested in one command.
#
#   scripts/three-amigos.sh            # no phone: in-memory phones, then six phones over real
#                                      # connections and a local directory (a few minutes)
#   scripts/three-amigos.sh --phone    # one real phone (the main test phone): the computer plays
#                                      # the three friends (terminal phones), see
#                                      # e2e/one-phone/three-amigos.yaml. DELETES firl dev's data on it.
#
# Days pass in seconds: every phone's clock is moved on together (a dev-only
# setting); the 48-hour rule itself never changes. The number of friends who
# must vouch never changes either (at least 3): with one or two real phones,
# the other friends are terminal phones on this computer.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
  "")
    cd core
    echo "── in-memory phones"
    cargo nextest run -p firl-node --features firl-node/dev --test amigos
    echo "── six phones over real connections and a local directory"
    cargo nextest run -p firl-node --features firl-node/dev,firl-node/host --test iroh three_amigos
    ;;
  --phone)
    (cd core && cargo build --release -p firl-cli)
    scripts/maestro-tests.sh three-amigos
    ;;
  -h|--help) sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//' ;;
  *) echo "usage: scripts/three-amigos.sh [--phone]" >&2; exit 2 ;;
esac
