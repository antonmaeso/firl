#!/usr/bin/env bash
# Three Amigos recovery (ADR 0063) in the core, tested in one command: in-memory
# phones, then six phones over real connections and a local directory (a few
# minutes). The app no longer offers it (ADR 0069, point 8).
#
#   scripts/three-amigos.sh
#
# Days pass in seconds: every phone's clock is moved on together (a dev-only
# setting); the 48-hour rule itself never changes.
set -euo pipefail
cd "$(dirname "$0")/../core"
case "${1:-}" in
  "") ;;
  -h|--help) sed -n '2,9p' ../scripts/three-amigos.sh | sed 's/^# \{0,1\}//'; exit 0 ;;
  *) echo "usage: scripts/three-amigos.sh" >&2; exit 2 ;;
esac
echo "── in-memory phones"
cargo nextest run -p firl-node --features firl-node/dev --test amigos --test dev_vouches
echo "── six phones over real connections and a local directory"
cargo nextest run -p firl-node --features firl-node/dev,firl-node/host --test iroh three_amigos
