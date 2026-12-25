#!/usr/bin/env python3
"""Convierte trayectorias reales en un stream de eventos de orquestador (JSONL), en el orden real de cada trayectoria.
- prefijo registrado = system prompt (+ tools JSON en OpenHands)
- intentos del mismo issue (instance_id) = ramas: se crea una sesion base con los mensajes comunes a todos los intentos
  (prefijo comun real, mensaje a mensaje) y cada intento hace fork desde ahi
- concurrencia: ventana de W agentes activos, round-robin; al terminar, la sesion queda viva (freeze opcional)
- antes de cada mensaje del asistente se lee el contexto entero (armar el prompt de la llamada al LLM)
uso: build_events.py <nebius|swegym> <parquet> <N trayectorias> <W> <salida.jsonl>"""
import sys, json, collections
import pyarrow.parquet as pq

src, path, N, W, out = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5]
cols = ["instance_id", "trajectory"] if src == "nebius" else ["instance_id", "messages", "tools"]
rows = []
for pth in path.split(","):
    rows += pq.read_table(pth, columns=cols).to_pylist()
rows = rows[:N]
import os
if os.environ.get("SINGLE") == "1":  # un solo intento por issue: sin ramas
    seen = set(); rows = [r for r in rows if not (r["instance_id"] in seen or seen.add(r["instance_id"]))]

def conv(r):
    """-> (prefix_text, [(role, text)])"""
    if src == "nebius":
        tr = r["trajectory"]; sp = tr[0].get("system_prompt") or ""
        msgs = [(("assistant" if x["role"] == "ai" else x["role"]), x["text"] or "") for x in tr[1:]]
        return sp, msgs
    m = r["messages"]
    tools = json.dumps(r["tools"], ensure_ascii=False, separators=(",", ":"))
    pre = (m[0]["content"] or "") + "\n<tools>\n" + tools
    msgs = []
    for x in m[1:]:
        txt = x["content"] or ""
        if x.get("tool_calls"):
            txt += "\n<tool_calls>" + json.dumps([{"name": c["function"]["name"], "arguments": c["function"]["arguments"]} for c in x["tool_calls"]], ensure_ascii=False, separators=(",", ":"))
        msgs.append((x["role"], txt))
    return pre, msgs

frame = lambda role, text: "\n<" + role + ">\n" + text
trajs = [conv(r) for r in rows]
gid = [r["instance_id"] for r in rows]
groups = collections.OrderedDict()
for i, g in enumerate(gid): groups.setdefault(g, []).append(i)
prefixes = {}; ev = open(out, "w")
def emit(**k): ev.write(json.dumps(k, ensure_ascii=False) + "\n")
for i, (p, _) in enumerate(trajs):
    if p not in prefixes: prefixes[p] = len(prefixes) + 1; emit(op="prefix", p=prefixes[p], data=p)

# prefijo comun (en mensajes) de todos los intentos de cada grupo, con el mismo system prompt
lcp = {}
for g, ids in groups.items():
    if len(ids) < 2 or len({trajs[i][0] for i in ids}) > 1: lcp[g] = 0; continue
    ms = [trajs[i][1] for i in ids]; k = 0
    while all(len(m) > k for m in ms) and all(m[k] == ms[0][k] for m in ms): k += 1
    lcp[g] = k
next_sid = [1]
def sid(): next_sid[0] += 1; return next_sid[0] - 1
queue = list(range(len(trajs))); active = collections.deque(); pos = {}; sess = {}
base = {}; pending = {g: len(ids) for g, ids in groups.items()}
stats = collections.Counter()
qi = 0
while qi < len(queue) or active:
    while qi < len(queue) and len(active) < W:
        i = queue[qi]; qi += 1; g = gid[i]; p = prefixes[trajs[i][0]]; k = lcp[g]
        if k > 0:
            if g not in base:
                b = sid(); base[g] = b; emit(op="new", s=b, p=p); stats["bases"] += 1
                for role, text in trajs[i][1][:k]: emit(op="append", s=b, data=frame(role, text)); stats["base_bytes"] += len(frame(role, text).encode())
            s = sid(); emit(op="fork", s=s, src=base[g]); stats["forks"] += 1
            stats["fork_shared_bytes"] += sum(len(frame(r_, t_).encode()) for r_, t_ in trajs[i][1][:k])
            pending[g] -= 1
            if pending[g] == 0: emit(op="drop", s=base[g])
        else:
            s = sid(); emit(op="new", s=s, p=p)
        stats["sessions"] += 1; stats["prefix_bytes"] += len(trajs[i][0].encode())
        sess[i] = s; pos[i] = k; active.append(i)
    if not active: break
    i = active.popleft(); msgs = trajs[i][1]
    if pos[i] < len(msgs):
        role, text = msgs[pos[i]]; pos[i] += 1
        if role == "assistant": emit(op="read", s=sess[i]); stats["reads"] += 1
        emit(op="append", s=sess[i], data=frame(role, text)); stats["appends"] += 1; stats["msg_bytes"] += len(frame(role, text).encode())
        active.append(i)
    else:
        emit(op="done", s=sess[i])
emit(op="end")
stats["logical_bytes"] = stats["prefix_bytes"] + stats["fork_shared_bytes"] + stats["msg_bytes"]
stats.update(trajectories=len(trajs), instances=len(groups), distinct_prefixes=len(prefixes), window=W)
print(json.dumps({"source": src, "file": path, **stats}))
