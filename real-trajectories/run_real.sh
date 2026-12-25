#!/bin/bash
# Matriz de replay con trayectorias reales. Un proceso por corrida (RSS limpio). Salida cruda: results/real.jsonl
# Corre desde real-trajectories/. El ejemplo replay se compila en ../ctxarena. PY: python con ctxarena, pyarrow y blake3.
cd "$(dirname "$0")"
B=../ctxarena/target/release/examples/replay; PY=${PY:-python3}; OUT=results/real.jsonl
mkdir -p results; : > $OUT
tag() { sed "s|^{|{\"dataset\":\"$1\",\"rep\":$2,\"variant\":\"$3\",|" >> $OUT; }
for ds in nebius_full nebius_single swegym_full swegym_single; do
  E=events/$ds.jsonl
  for rep in 1 2 3; do
    $B $E raw | tag $ds $rep rust_raw
    CTX_CODEC=zstd1 $B $E arena | tag $ds $rep rust_zstd1
    CTX_CODEC=lz4 $B $E arena | tag $ds $rep rust_lz4
    CTX_CODEC=zstd1 FREEZE=1 $B $E arena | tag $ds $rep rust_zstd1_freeze
    CTX_CODEC=lz4 FREEZE=1 $B $E arena | tag $ds $rep rust_lz4_freeze
    $PY replay.py $E py_copies | tag $ds $rep py_copies
    $PY replay.py $E py_shared | tag $ds $rep py_shared
    $PY replay.py $E arena --codec zstd1 | tag $ds $rep py_arena_zstd1
    $PY replay.py $E arena --codec lz4 | tag $ds $rep py_arena_lz4
    $PY replay.py $E arena --codec zstd1 --freeze | tag $ds $rep py_arena_zstd1_freeze
    $PY replay.py $E arena --codec lz4 --freeze | tag $ds $rep py_arena_lz4_freeze
    MALLOC_MMAP_THRESHOLD_=131072 $PY replay.py $E py_copies | tag $ds $rep py_copies_mmapthr
    MALLOC_MMAP_THRESHOLD_=131072 $PY replay.py $E py_shared | tag $ds $rep py_shared_mmapthr
    MALLOC_MMAP_THRESHOLD_=131072 $PY replay.py $E arena --codec zstd1 --freeze | tag $ds $rep py_arena_zstd1_freeze_mmapthr
  done
  # descomposicion de la ganancia (bytes fisicos), acumulando una tecnica por vez
  CTX_CODEC=none CTX_DEDUP=0 NO_PREFIX=1 NO_FORK=1 $B $E arena | tag $ds 1 abl0_nada
  CTX_CODEC=none CTX_DEDUP=0 NO_FORK=1 $B $E arena | tag $ds 1 abl1_prefijo
  CTX_CODEC=none CTX_DEDUP=0 $B $E arena | tag $ds 1 abl2_fork
  CTX_CODEC=none CTX_DEDUP=1 $B $E arena | tag $ds 1 abl3_dedup
  CTX_CODEC=zstd1 CTX_DEDUP=1 $B $E arena | tag $ds 1 abl4_zstd1
  CTX_CODEC=zstd1 CTX_DEDUP=1 FREEZE=1 $B $E arena | tag $ds 1 abl5_freeze
  CTX_CODEC=zstd1 CTX_DEDUP=1 NO_PREFIX=1 NO_FORK=1 $B $E arena | tag $ds 1 abl_solo_cdc_dedup_zstd
  CTX_CODEC=zstd1 CTX_DEDUP=0 NO_PREFIX=1 NO_FORK=1 $B $E arena | tag $ds 1 abl_solo_zstd
done
echo "listo $(wc -l < $OUT) corridas"
