#!/usr/bin/env python3
"""Demo: simula un orquestador con N agentes (system prompt + tools compartidos por rol, historial que crece,
forks para explorar ramas, agentes que terminan y otros que arrancan) y mide RAM real (VmRSS) y latencia.
Cada modo corre en su propio proceso para que el RSS sea limpio.

  baseline_shared : Python puro, listas de str; el system prompt es el MISMO objeto en todas las sesiones (mejor caso Python)
  baseline_copies : Python puro, cada sesion tiene su copia (lo normal si se cargan de JSON/DB/checkpoints)
  arena           : ctxarena (prefijo compartido + CDC + dedup + zstd + freeze de sesiones quietas)
"""
import argparse, json, random, time, sys, os
sys.path.insert(0, os.path.dirname(__file__))
from workload import load_corpus, roles, zipf_cdf, pick, turn
import ctxarena

def rss():
    for l in open("/proc/self/status"):
        if l.startswith("VmRSS:"): return int(l.split()[1]) * 1024

def fresh(s):  # copia real de un str (Python comparte por referencia si no)
    return (s + " ")[:-1]

def p99(v):
    v = sorted(v); return (sum(v) / len(v), v[min(len(v) - 1, len(v) * 99 // 100)]) if v else (0, 0)

ap = argparse.ArgumentParser()
ap.add_argument("--mode", default="arena", choices=["baseline_shared", "baseline_copies", "arena"])
ap.add_argument("--agents", type=int, default=500); ap.add_argument("--turns", type=int, default=20000)
ap.add_argument("--toon", action="store_true"); ap.add_argument("--verify", action="store_true")
ap.add_argument("--policy-file", default=None); ap.add_argument("--no-freeze", action="store_true"); ap.add_argument("--seed", type=int, default=2026)
a = ap.parse_args()
rng = random.Random(a.seed); corp = load_corpus(); sysp = roles(corp, rng)
fmt = (lambda o: ctxarena.to_toon(o)) if a.toon else (lambda o: json.dumps(o, ensure_ascii=False, separators=(",", ":")))
def frame(role, content): return "\n<" + role + ">\n" + (content if isinstance(content, str) else fmt(content))

r0 = rss()
pol = json.load(open(a.policy_file))["best"] if a.policy_file else {}
arena = ctxarena.Arena(**pol) if a.mode == "arena" else None
pref = [arena.register_prefix(p) for p in sysp] if arena else None
base = {}                      # sid -> list[str]  (modo baseline, o sombra en --verify)
role_of = {}; turns_of = {}; next_sid = [0]
def new_agent():
    role = rng.randrange(3)
    if arena: sid = arena.create_session(pref[role])
    else: next_sid[0] += 1; sid = next_sid[0]
    if not arena or a.verify:
        base[sid] = [sysp[role] if a.mode != "baseline_copies" else fresh(sysp[role])]
    role_of[sid] = role; turns_of[sid] = 0; return sid
agents = [new_agent() for _ in range(a.agents)]
cdf = zipf_cdf(a.agents); idc = 1
lat_read, lat_app = [], []; forks = drops = frozen = checks = 0; ok = True; ctx_bytes = 0
for t in range(a.turns):
    i = pick(cdf, rng); sid = agents[i]
    msgs, idc = turn(rng, corp, idc)
    framed = [frame(r, c) for r, c in msgs]
    t0 = time.perf_counter_ns()
    if arena:
        for (r, c) in msgs: arena.append_message(sid, r, c, toon=a.toon) if not isinstance(c, str) else arena.append_message(sid, r, c)
    else:
        base[sid].extend(framed if a.mode == "baseline_shared" else [fresh(x) for x in framed])
    lat_app.append(time.perf_counter_ns() - t0)
    if arena and a.verify: base[sid].extend(framed)
    t0 = time.perf_counter_ns()
    ctx = arena.read_text(sid) if arena else "".join(base[sid])   # armar el prompt del turno
    lat_read.append(time.perf_counter_ns() - t0); ctx_bytes += len(ctx)
    if arena and a.verify and t % 25 == 0:
        checks += 1; ok &= ctx == "".join(base[sid])
    turns_of[sid] += 1
    if rng.random() < 0.02:   # fork: rama para explorar otra estrategia
        if arena: f = arena.fork(sid)
        else: next_sid[0] += 1; f = next_sid[0]
        if not arena or a.verify:
            base[f] = list(base[sid]) if a.mode != "baseline_copies" else [fresh(x) for x in base[sid]]
        role_of[f] = role_of[sid]; turns_of[f] = turns_of[sid]; agents[rng.randrange(len(agents))] = f; forks += 1
    if rng.random() < 0.01:   # un agente termina, arranca otro
        j = rng.randrange(len(agents)); old = agents[j]
        if old not in agents[:j] + agents[j + 1:]:
            if arena: arena.drop_session(old)
            base.pop(old, None); drops += 1
        agents[j] = new_agent()
    if arena and not a.no_freeze and t % 500 == 499: frozen += arena.freeze_idle(1500)
if arena and not a.no_freeze: arena.compact()
r1 = rss()
live = set(agents) | (set(arena.sessions()) if arena else set(base))
if arena and a.verify:
    for s in arena.sessions(): checks += 1; ok &= arena.read_text(s) == "".join(base[s])
    arena.check()
st = arena.stats() if arena else {}
logical = st.get("logical_bytes") if arena else sum(len(x.encode()) for v in base.values() for x in v)
rm, r99 = p99(lat_read); am, a99 = p99(lat_app)
print(json.dumps({"mode": a.mode, "toon": a.toon, "agents": a.agents, "turns": a.turns, "seed": a.seed, "policy": arena.policy() if arena else None,
    "sessions_alive": st.get("sessions", len(base)), "forks": forks, "drops": drops, "frozen": frozen,
    "logical_mib": round(logical / 2**20, 1), "rss_delta_mib": round((r1 - r0) / 2**20, 1),
    "arena_physical_mib": round(st["physical_bytes"] / 2**20, 1) if arena else None,
    "read_mean_us": round(rm / 1000, 1), "read_p99_us": round(r99 / 1000, 1), "append_mean_us": round(am / 1000, 1), "append_p99_us": round(a99 / 1000, 1),
    "avg_ctx_kib": round(ctx_bytes / a.turns / 1024, 1),
    "verify": a.verify, "checks": checks, "bytes_equal": ok if a.verify else "n/a"}))
