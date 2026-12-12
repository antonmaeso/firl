#!/usr/bin/env bash
# Roadmap 1.10: the property tests at full size. Runs 10,000 random
# simulator runs (FIRL_SIM_RUNS to change it, FIRL_SIM_FIRST for the first
# seed) in the seeded release build, spread over every CPU, so any failing
# seed replays byte for byte with scripts/sim-seeded.sh (ADR 0032).
#
#   scripts/property-runs.sh
#   FIRL_SIM_RUNS=50000 FIRL_SIM_FIRST=10000 scripts/property-runs.sh
set -euo pipefail
export FIRL_SIM_RUNS="${FIRL_SIM_RUNS:-10000}"
export FIRL_SIM_FIRST="${FIRL_SIM_FIRST:-0}"
exec "$(dirname "$0")/sim-seeded.sh" --release --test random_runs \
  random_runs_keep_the_group_rules -- --nocapture
