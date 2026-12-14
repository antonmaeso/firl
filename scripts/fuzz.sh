#!/usr/bin/env bash
# Roadmap 1.11: runs the fuzz targets in core/fuzz, one after the other,
# each for SECONDS (default 60; the roadmap's bar is 3600). Needs nightly
# Rust and cargo-fuzz:
#   rustup toolchain install nightly --profile minimal && cargo install cargo-fuzz
#
#   scripts/fuzz.sh                  # every target, 60 s each
#   scripts/fuzz.sh 3600             # the 1-hour runs
#   scripts/fuzz.sh 600 sync direct  # some targets
#
# Seeds are (re)written to core/fuzz/corpus/<target>/ first; what the
# fuzzer finds is kept there too. A crash stops the script and leaves its
# input in core/fuzz/artifacts/<target>/ (replay: cargo +nightly fuzz run
# <target> <file>). Extra libFuzzer flags: FUZZ_FLAGS="-jobs=4 -workers=4".
set -euo pipefail
secs="${1:-60}"
shift || true
cd "$(dirname "$0")/../core"
targets=("$@")
if [ ${#targets[@]} -eq 0 ]; then
  mapfile -t targets < <(cargo +nightly fuzz list)
fi
# Build for the host: a prebuilt cargo-fuzz (as CI installs it) is a musl
# binary and would otherwise target musl, which nightly here doesn't have.
host="$(rustc +nightly -vV | sed -n 's/^host: //p')"
cargo run -q --release --manifest-path fuzz/Cargo.toml --example write_seeds -- fuzz/corpus
for t in "${targets[@]}"; do
  echo "=== $t: ${secs} s"
  # -timeout: one input taking over 10 s counts as a hang;
  # -rss_limit_mb: over 2 GB counts as running out of memory.
  # shellcheck disable=SC2086
  cargo +nightly fuzz run --target "$host" "$t" "fuzz/corpus/$t" -- \
    -max_total_time="$secs" -timeout=10 -rss_limit_mb=2048 -print_final_stats=1 ${FUZZ_FLAGS:-}
done
