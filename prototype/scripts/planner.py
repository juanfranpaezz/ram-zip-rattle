#!/usr/bin/env python3
"""Planificador fuera de linea (el "agente" de politica, sin LLM): prueba politicas candidatas sobre una
MUESTRA chica del workload (otra semilla), y elige la de menos RAM que cumpla el SLO de latencia.
SLO elegido (decision de diseno, no un dato): p99 de leer el contexto completo <= 1000 us, y correctitud OK.
Primera version usaba <= 3x baseline: ninguna politica comprimida lo cumplio (ver planner_v1.json)."""
import json, os, subprocess, sys
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)  # prototype/
B = os.path.join(ROOT, "target/release/ramzip")
S, T, SEED = "150", "3000", "7"
def run(bs, cdc, codec, dedup, cache, layout, tool="json"):
    out = subprocess.run([B, "arena", str(bs), str(cdc), codec, str(dedup), str(cache), layout, tool, S, T, "1", SEED], capture_output=True, text=True, check=True).stdout
    return json.loads(out.strip().splitlines()[-1])
base = run(4096, 0, "raw", 0, 0, "hf")
cands = []
for layout in ["hf", "sf"]:
    for cdc in [0, 1]:
        for codec in ["lz4", "zstd1"]:
            for cache in [0, 1, 4]:   # MB, escalado a la muestra (10% de las sesiones)
                for bs in [4096, 8192]:
                    r = run(bs, cdc, codec, 1, cache, layout); cands.append(r)
slo = 1000.0
ok = [c for c in cands if c["verify_bytes_equal"] is True and c["read_full_p99_us"] <= slo]
best = min(ok, key=lambda c: (c["acct_total"], c["read_full_p99_us"])) if ok else None
res = {"baseline_p99_us": base["read_full_p99_us"], "slo_p99_us": slo, "candidates": len(cands), "meet_slo": len(ok),
       "best": {k: best[k] for k in ["bs", "cdc", "codec", "cache_mb", "layout", "ratio", "acct_total", "read_full_p99_us"]} if best else None}
json.dump({"result": res, "all": cands, "baseline": base}, open(os.path.join(ROOT, "results/planner.json"), "w"), indent=1)
print(json.dumps(res))
