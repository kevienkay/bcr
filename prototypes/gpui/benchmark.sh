#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --locked
mkdir -p results
for lines in 10000 100000; do
  for run in 1 2 3; do
    ./target/release/bcr-gpui-probe --lines "$lines" --benchmark --exit-after-benchmark \
      --output "$PWD/results/${lines}-plain-${run}.json"
  done
done
./target/release/bcr-gpui-probe --lines 100000 --highlight --benchmark --exit-after-benchmark \
  --output "$PWD/results/100000-highlight.json"
