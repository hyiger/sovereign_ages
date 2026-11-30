#!/usr/bin/env bash
# The Explore order benchmark (crates/sim/examples/explore_coverage.rs; its module docs
# define every measure).
#
# Usage:
#   scripts/explore_bench.sh tuning  [OUT.csv] [more example options]   # seeds 11..16: tune on these
#   scripts/explore_bench.sh holdout [OUT.csv] [more example options]   # seeds 101..106: judge on these
#   scripts/explore_bench.sh perf    [more example options]             # 20 explorers on a Huge map
#
# A seed set runs every run with salts 0,1,2 (three random streams of the explorers on
# the same maps; add "--salt 0" for a run in a third of the time), writes one CSV row per
# run (default target/explore-bench/<set>.csv) and the printed tables next to it
# (<OUT>.txt). Compare result files with
#   python3 -I scripts/compare_explore.py BASE.csv NEW.csv [--land] [--maps]
# The baseline of the order as first benchmarked (commit c2a9960) is in docs/explore_bench/:
# baseline-{tuning,holdout}.{csv,txt}, baseline-perf.txt, and baseline-holdout-salts345.csv
# (the holdout set with salts 3,4,5: compared with --ignore-salt against the baseline it
# shows what chance alone changes).
set -euo pipefail
cd "$(dirname "$0")/.."

mode="${1:-}"
shift || true
case "$mode" in
  tuning | holdout)
    out="target/explore-bench/$mode.csv"
    if [[ $# -gt 0 && "$1" != --* ]]; then
      out="$1"
      shift
    fi
    mkdir -p "$(dirname "$out")"
    cargo build --release -q -p sovereign-sim --example explore_coverage
    start=$(date +%s)
    cargo run --release -q -p sovereign-sim --example explore_coverage -- --suite "$mode" --csv "$out" "$@" | tee "${out%.csv}.txt"
    echo "wall time $(($(date +%s) - start)) s" | tee -a "${out%.csv}.txt"
    ;;
  perf)
    cargo run --release -q -p sovereign-sim --example explore_coverage -- --perf "$@"
    ;;
  *)
    sed -n '2,18p' "$0"
    exit 1
    ;;
esac
