#!/usr/bin/env python3
"""Replay de trayectorias reales en Python: baselines (copia por sesion / textos compartidos) y ctxarena.
uso: replay.py <events.jsonl> <py_copies|py_shared|arena> [--codec zstd1|lz4] [--freeze]
Los eventos se leen en streaming: cada mensaje llega como un str nuevo, como desde la red."""
import sys, json, time, argparse
from blake3 import blake3
import ctxarena

def rss():
    for l in open("/proc/self/status"):
        if l.startswith("VmRSS:"): return int(l.split()[1]) * 1024
def loadavg(): return " ".join(open("/proc/loadavg").read().split()[:3])
def fresh(s): return (s + " ")[:-1]
def pct(v):
    v = sorted(v); return (sum(v) / len(v), v[min(len(v) - 1, len(v) * 99 // 100)]) if v else (0, 0)

ap = argparse.ArgumentParser(); ap.add_argument("events"); ap.add_argument("mode", choices=["py_copies", "py_shared", "arena"])
ap.add_argument("--codec", default="zstd1"); ap.add_argument("--freeze", action="store_true")
a = ap.parse_args()
load0 = loadavg(); T0 = time.time()
r0 = rss()
arena = ctxarena.Arena(codec=a.codec) if a.mode == "arena" else None
pre = {}; sess = {}; m = {}
lr, la = [], []; h = blake3(); rb = 0
with open(a.events, encoding="utf-8") as f:
    for line in f:
        e = json.loads(line); op = e["op"]; s = e.get("s")
        if op == "prefix":
            pre[e["p"]] = arena.register_prefix(e["data"]) if arena else e["data"]
        elif op == "new":
            if arena: m[s] = arena.create_session(pre[e["p"]])
            else: sess[s] = [pre[e["p"]] if a.mode == "py_shared" else fresh(pre[e["p"]])]
        elif op == "fork":
            if arena: m[s] = arena.fork(m[e["src"]])
            else: sess[s] = list(sess[e["src"]]) if a.mode == "py_shared" else [fresh(x) for x in sess[e["src"]]]
        elif op == "append":
            d = e["data"]; t0 = time.perf_counter_ns()
            if arena: arena.append(m[s], d)
            else: sess[s].append(d)
            la.append(time.perf_counter_ns() - t0)
        elif op == "read":
            t0 = time.perf_counter_ns()
            ctx = arena.read_text(m[s]) if arena else "".join(sess[s])
            lr.append(time.perf_counter_ns() - t0)
            b = ctx.encode(); h.update(b); rb += len(b); del ctx, b
        elif op == "drop":
            if arena: arena.drop_session(m.pop(s))
            else: del sess[s]
        elif op == "done":
            if arena and a.freeze: arena.freeze(m[s])
        e = None
if arena and a.freeze: arena.compact()
r1 = rss(); load1 = loadavg()
hf = blake3(); logical = 0
for k in sorted(m if arena else sess):
    b = arena.read_context(m[k]) if arena else "".join(sess[k]).encode()
    hf.update(b); logical += len(b)
st = arena.stats() if arena else {}
if arena: arena.check()
rm, r99 = pct(lr); am, a99 = pct(la)
print(json.dumps({"impl": "python", "mode": a.mode, "policy": (a.codec + (":freeze" if a.freeze else "")) if arena else a.mode,
    "sessions": len(m if arena else sess), "logical": logical, "physical": st.get("physical_bytes"), "rss_delta": r1 - r0,
    "read_mean_us": round(rm / 1000, 1), "read_p99_us": round(r99 / 1000, 1), "append_mean_us": round(am / 1000, 2), "append_p99_us": round(a99 / 1000, 2),
    "reads": len(lr), "read_bytes": rb, "reads_digest": h.hexdigest()[:16], "final_digest": hf.hexdigest()[:16],
    "malloc_mmap_threshold": __import__("os").environ.get("MALLOC_MMAP_THRESHOLD_"), "load_start": load0, "load_end": load1, "elapsed_s": round(time.time() - T0, 1)}))
