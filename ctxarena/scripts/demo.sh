#!/bin/bash
# Demo de orquestador: 500 agentes, 20k turnos. Cada modo en su propio proceso. Salida: results/demo.jsonl
set -e
cd "$(dirname "$0")/.."
PY=${PY:-python3}   # needs the ctxarena wheel installed (see README)
OUT=results/demo.jsonl; : > $OUT
$PY demo/plan_policy.py > results/plan.txt
$PY demo/plan_policy.py --toon > results/plan_toon.txt
for seed in 2026 11; do
  $PY demo/orchestrator.py --mode baseline_shared --seed $seed >> $OUT
  $PY demo/orchestrator.py --mode baseline_copies --seed $seed >> $OUT
  $PY demo/orchestrator.py --mode arena --seed $seed >> $OUT
  $PY demo/orchestrator.py --mode arena --policy-file results/policy.json --seed $seed >> $OUT
  $PY demo/orchestrator.py --mode baseline_shared --toon --seed $seed >> $OUT
  $PY demo/orchestrator.py --mode arena --toon --policy-file results/policy_toon.json --seed $seed >> $OUT
done
$PY demo/orchestrator.py --mode arena --verify >> $OUT
$PY demo/orchestrator.py --mode arena --toon --verify --policy-file results/policy_toon.json >> $OUT
echo "listo: $OUT"
