#!/usr/bin/env bash
# Runs the simulator tests in a seeded build (ADR 0032, K19): every random
# value in a seeded run, vodozemac's included, comes from the seed, so a
# run replays byte for byte. The cfg is set here only, with its own target
# directory, so it never reaches a normal or release build.
#
#   scripts/sim-seeded.sh                       # all firl-prototype tests
#   FIRL_SIM_SEED=260 scripts/sim-seeded.sh --test random_runs replay -- --nocapture
set -euo pipefail
cd "$(dirname "$0")/../core"
RUSTFLAGS='--cfg getrandom_backend="custom"' CARGO_TARGET_DIR=target/seeded \
  cargo test -p firl-prototype "$@"
