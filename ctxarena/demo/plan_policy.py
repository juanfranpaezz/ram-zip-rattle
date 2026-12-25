#!/usr/bin/env python3
"""Planificador fuera de linea: genera una MUESTRA (otra semilla, 40 agentes x 25 turnos), prueba 18 politicas
y guarda la mejor (menor RAM que cumpla el SLO de lectura p99) en results/policy.json. Sin LLM, sin red."""
import json, random, sys, os
sys.path.insert(0, os.path.dirname(__file__))
from workload import load_corpus, roles, turn
import ctxarena
toon = "--toon" in sys.argv
slo = float(next((x.split("=")[1] for x in sys.argv if x.startswith("--slo=")), 1000))
rng = random.Random(7); corp = load_corpus(); sysp = roles(corp, rng)
fmt = (lambda o: ctxarena.to_toon(o)) if toon else (lambda o: json.dumps(o, ensure_ascii=False, separators=(",", ":")))
samples = []; idc = 1
for s in range(40):
    msgs = []
    for _ in range(25):
        m, idc = turn(rng, corp, idc)
        msgs.append("".join("\n<" + r + ">\n" + (c if isinstance(c, str) else fmt(c)) for r, c in m).encode())
    samples.append(msgs)
res = ctxarena.plan(samples, prefix=sysp[0].encode(), slo_p99_us=slo)
os.makedirs("results", exist_ok=True)
out = "results/policy_toon.json" if toon else "results/policy.json"
json.dump(res, open(out, "w"), indent=1)
c = sorted(res["candidates"], key=lambda r: r["physical"])
print("mejor:", res["best"])
for r in c[:5]: print(f'{r["codec"]:6} {"cdc" if r["cdc"] else "fix"}{r["block_size"]:<5} ratio {r["ratio"]:.2f} p99 {r["read_p99_us"]:.0f}us ok={r["ok"]}')
print("candidatos:", len(c), "cumplen SLO:", sum(1 for r in c if r["ok"] and r["read_p99_us"] <= slo))
