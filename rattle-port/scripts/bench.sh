#!/bin/bash
# Corre el mismo programa (misma semilla, mismas operaciones) con el almacen de Rattle (O3) y con el puerto en Rust.
# 3 repeticiones por configuracion. Salida: results/bench.txt
set -u
here=$(cd "$(dirname "$0")/.." && pwd)
tree=${RATTLE_TREE:-$here/tree}
rt=$tree/rattle/bazel-bin/ramzip/bench/bench
rs=$here/rust-ref/target/release/rust-ref
out=$here/results/bench.txt
: > $out
for cfg in "4096 256 2000000" "65536 4096 1000000" "1048576 64 2000000"; do
  for rep in 1 2 3; do
    for impl in rattle rust; do
      bin=$rt; [ $impl = rust ] && bin=$rs
      start=$(date +%s%N)
      res=$(nice -n 10 $bin $cfg)
      end=$(date +%s%N)
      echo "impl=$impl cfg=[$cfg] rep=$rep wall_ms=$(( (end - start) / 1000000 )) :: $(echo "$res" | tr '\n' ' ')" >> $out
    done
  done
done
cat $out
