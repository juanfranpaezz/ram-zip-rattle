#!/bin/bash
# Corre toda la matriz de mediciones (256 MiB por dataset). Salida: results/raw.jsonl
cd "$(dirname "$0")/.."
B=target/release/ramzip
OUT=../results/raw.jsonl; : > $OUT
export MB=256
echo "# $(date -Iseconds) $(nproc) cpus, $(grep -m1 'model name' /proc/cpuinfo)" > ../results/env.txt
for d in logs json text agents_packed agents_aligned random; do
  $B whole $d >> $OUT
  $B cdc $d >> $OUT
  for c in raw lz4 zstd1; do if [ $c = raw ]; then $B rss $d raw 4096 0 >> $OUT; else $B rss $d $c 4096 1 >> $OUT; fi; done
  $B bench $d none 4096 0 64 20000 >> $OUT
  $B bench $d lz4 4096 0 64 20000 >> $OUT
  $B bench $d lz4 4096 1 64 20000 >> $OUT
  $B bench $d zstd1 4096 1 64 20000 >> $OUT
  $B bench $d zstd1 65536 1 64 20000 >> $OUT
  $B bench $d zlib6 4096 1 64 20000 >> $OUT
  $B bench $d lz4 4096 1 0 20000 >> $OUT
done
echo DONE >> ../results/run_all.done
