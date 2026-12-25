#!/bin/bash
# Segunda vuelta: cache caliente con zipf, estado intermedio por registro, TOON vs JSON, arena de agentes
cd "$(dirname "$0")/.."; B=target/release/ramzip; O=../results/v2.jsonl; : > $O
export MB=256
for d in logs json; do for c in lz4 zstd1; do for k in 0 655 3277 6554 16384; do $B zipf $d $c 4096 1 $k zipf 300000 >> $O; done; $B zipf $d $c 4096 1 6554 uniform 300000 >> $O; done; done
$B records json uniform >> $O; $B records json zipf >> $O
$B records file:../../data/api.jsonl uniform >> $O; $B records file:../../data/api.toon uniform >> $O
for f in api.json api.jsonl api.pretty.json api.toon; do $B whole file:../../data/$f >> $O; for c in lz4 zstd1 zlib6; do $B bench file:../../data/$f $c 4096 1 64 20000 >> $O; done; $B bench file:../../data/$f zstd1 65536 1 64 20000 >> $O; done
A="1500 30000"
$B arena 4096 0 raw 0 0 hf json $A 0 >> $O
$B arena 4096 0 zstd1 0 0 hf json $A 1 >> $O
$B arena 4096 0 lz4 0 0 hf json $A 1 >> $O
for k in 0 16 64; do $B arena 4096 0 zstd1 1 $k hf json $A 1 >> $O; $B arena 4096 1 zstd1 1 $k sf json $A 1 >> $O; $B arena 4096 1 lz4 1 $k sf json $A 1 >> $O; done
$B arena 4096 1 zstd1 1 16 sf toon $A 1 >> $O; $B arena 4096 0 raw 0 0 sf toon $A 0 >> $O; $B arena 4096 1 lz4 1 16 sf toon $A 1 >> $O
echo DONE > ../results/v2.done
