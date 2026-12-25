#!/bin/bash
# Rebuilds data/corpus.txt: 300 MB of text (code and docs) from a Rattle checkout, used by the
# synthetic "text" and "agents_*" datasets and by the synthetic agent workloads.
#   RATTLE_TREE=/path/to/rattle prototype/scripts/make_corpus.sh   (from the repo root)
set -euo pipefail
cd "$(dirname "$0")/../.."   # repo root
T=${RATTLE_TREE:-./rattle}
[ -d "$T" ] || { echo "RATTLE_TREE=$T not found" >&2; exit 2; }
mkdir -p data
find "$T" -path "$T/.git" -prune -o -type f \( -name '*.rt' -o -name '*.antt' -o -name '*.md' -o -name '*.lean' -o -name '*.rs' -o -name '*.py' -o -name '*.txt' \) -print0 | sort -z | xargs -0 cat | head -c 300000000 > data/corpus.txt
ls -la data/corpus.txt
