#!/bin/bash
# Simple baselines vs ctxarena on the same event streams. One process per run. Output: results/baselines.jsonl
# Runs from real-trajectories/. PY: a Python with ctxarena, zstandard and blake3 installed.
cd "$(dirname "$0")"
PY=${PY:-python3}; OUT=results/baselines.jsonl
mkdir -p results; : > $OUT
for ds in nebius_full nebius_single swegym_full swegym_single; do
  for m in py_copies arena zmsg1 zmsg1_dict zmsg3_dict gzip_msg zsess1 zsess3 pickle_zstd; do
    RELOCATE=1 nice -n 10 $PY baselines.py events/$ds.jsonl $m | sed "s|^{|{\"dataset\":\"$ds\",|" >> $OUT
  done
done
echo "done: $(wc -l < $OUT) runs"
