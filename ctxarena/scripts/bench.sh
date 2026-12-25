#!/bin/bash
# Matriz reproducible: cada modo en su propio proceso (RSS limpio), 3 semillas, y una corrida con verificacion contra copia sin comprimir.
set -e
cd "$(dirname "$0")/.."
cargo build --release -j2 --example bench 2>/dev/null
B=target/release/examples/bench
OUT=results/bench.jsonl; mkdir -p results; : > $OUT
for tool in json toon; do for mode in raw arena prefix prefix_freeze; do for seed in 2026 7 99; do
  $B $mode 1500 30000 $tool 0 $seed >> $OUT
done; done; done
for tool in json toon; do for mode in arena prefix prefix_freeze; do $B $mode 1500 30000 $tool 1 2026 >> $OUT; done; done
echo "listo: $OUT ($(wc -l < $OUT) corridas)"
