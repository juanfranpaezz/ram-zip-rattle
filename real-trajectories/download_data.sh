#!/bin/bash
# Downloads the trajectory datasets used for measurement (no login needed) and checks their sha256.
# The datasets are NOT part of this repository. See ../NOTICE for licenses.
#   nebius/SWE-agent-trajectories                 CC-BY-4.0
#   SWE-Gym/OpenHands-Sampled-Trajectories        no license declared on the card: local measurement only
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p data
B=https://huggingface.co/datasets
for i in 0 1 2 3; do
  f=data/nebius-0000$i.parquet
  [ -f "$f" ] || curl -sSL -o "$f" "$B/nebius/SWE-agent-trajectories/resolve/main/data/train-0000${i}-of-00012.parquet"
done
f=data/swegym-oh-00000.parquet
[ -f "$f" ] || curl -sSL -o "$f" "$B/SWE-Gym/OpenHands-Sampled-Trajectories/resolve/main/data/train.raw-00000-of-00003.parquet"
(cd data && sha256sum -c SHA256SUMS)
