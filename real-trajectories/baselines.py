#!/usr/bin/env python3
"""Simple baselines without dedup, replaying the same event stream as replay.py
(same full-context read before every assistant turn). Written for an independent audit, 25/12/2026.

usage: baselines.py <events.jsonl> <mode>      (RELOCATE=1 also reports rss_relocated)
modes:
  py_copies      one Python copy per session (same as replay.py py_copies)
  arena          ctxarena zstd1 + freeze (same configuration as the published number)
  zmsg1          zstd level 1, one frame per message, no dictionary
  zmsg1_dict     zstd level 1 per message with a trained dictionary (112 KiB, first 3000 appends; slightly optimistic)
  zmsg3_dict     same, level 3
  gzip_msg       zlib level 6 per message
  zsess1         active session: messages in clear + zstd1 frames of 64 KiB; when the session ends ('done')
                 the whole session is recompressed into ONE zstd1 frame
  zsess3         same, level 3
  pickle_zstd    active session in clear (list of str); when it ends, pickle.dumps(list) -> zstd1
In every baseline mode the prefix (system prompt) is stored once and shared by reference (a pointer, not dedup),
and a fork copies the list of immutable byte strings (reference copy, like the arena fork).
stored_bytes: ctxarena stats().physical_bytes; for the others, sum of sys.getsizeof of what is kept, shared objects counted once,
plus the dictionary. rss_relocated (RELOCATE=1, baselines only): the state is pickled, freed and reloaded in the same process,
which shows the RSS reachable without heap fragmentation."""
import sys, json, time, zlib, pickle, os
import zstandard as zstd
from blake3 import blake3

def rss():
    for l in open("/proc/self/status"):
        if l.startswith("VmRSS:"): return int(l.split()[1]) * 1024
def hwm():
    for l in open("/proc/self/status"):
        if l.startswith("VmHWM:"): return int(l.split()[1]) * 1024
def fresh(s): return (s + " ")[:-1]
def pct(v):
    v = sorted(v); return (sum(v) / len(v), v[min(len(v) - 1, len(v) * 99 // 100)]) if v else (0, 0)

ev_path, mode = sys.argv[1], sys.argv[2]
load0 = " ".join(open("/proc/loadavg").read().split()[:3]); T0 = time.time()
level = 3 if mode in ("zmsg3_dict", "zsess3") else 1
cdict = ddict = None
if mode.endswith("_dict"):
    samples = []
    with open(ev_path, encoding="utf-8") as f:
        for line in f:
            if '"op": "append"' in line[:20]:
                samples.append(json.loads(line)["data"].encode())
                if len(samples) >= 3000: break
    d = zstd.train_dictionary(112640, samples); del samples
    cd_ = zstd.ZstdCompressionDict(d.as_bytes()); cdict = cd_
    C = zstd.ZstdCompressor(level=level, dict_data=cd_); D = zstd.ZstdDecompressor(dict_data=cd_)
else:
    C = zstd.ZstdCompressor(level=level); D = zstd.ZstdDecompressor()
r0 = rss(); h0 = hwm()

if mode == "arena":
    import ctxarena
    A = ctxarena.Arena(codec="zstd1")

pre = {}; S = {}; lr = []; la = []; h = blake3(); rb = 0
CH = 65536
def enc(t): b = t.encode(); return C.compress(b) if mode.startswith("zmsg") else zlib.compress(b, 6)
def dec(b): return D.decompress(b) if mode.startswith("zmsg") else zlib.decompress(b)
with open(ev_path, encoding="utf-8") as f:
    for line in f:
        e = json.loads(line); op = e["op"]; s = e.get("s")
        if op == "prefix":
            pre[e["p"]] = A.register_prefix(e["data"]) if mode == "arena" else e["data"].encode()
        elif op == "new":
            if mode == "arena": S[s] = A.create_session(pre[e["p"]])
            elif mode == "py_copies": S[s] = [fresh(pre[e["p"]].decode())]
            elif mode in ("zsess1", "zsess3"): S[s] = [e["p"], [], [], 0, None]   # prefix, frames, tail (list of str), tail_len, unused
            elif mode == "pickle_zstd": S[s] = [e["p"], [], None]
            else: S[s] = [e["p"], []]
        elif op == "fork":
            src = S[e["src"]]
            if mode == "arena": S[s] = A.fork(src)
            elif mode == "py_copies": S[s] = [fresh(x) for x in src]
            elif mode in ("zsess1", "zsess3"): S[s] = [src[0], list(src[1]), list(src[2]), src[3], src[4]]
            elif mode == "pickle_zstd": S[s] = [src[0], list(src[1]), src[2]]
            else: S[s] = [src[0], list(src[1])]
        elif op == "append":
            d = e["data"]; t0 = time.perf_counter_ns(); x = S.get(s) if mode != "arena" else None
            if mode == "arena": A.append(S[s], d)
            elif mode == "py_copies": x.append(d)
            elif mode in ("zsess1", "zsess3"):
                x[2].append(d); x[3] += len(d)
                if x[3] >= CH: x[1].append(C.compress("".join(x[2]).encode())); x[2] = []; x[3] = 0
            elif mode == "pickle_zstd": x[1].append(d)
            else: x[1].append(enc(d))
            la.append(time.perf_counter_ns() - t0)
        elif op == "read":
            t0 = time.perf_counter_ns(); x = S.get(s) if mode != "arena" else None
            if mode == "arena": ctx = A.read_text(S[s])
            elif mode == "py_copies": ctx = "".join(x)
            elif mode in ("zsess1", "zsess3"): ctx = pre[x[0]].decode() + "".join(D.decompress(b).decode() for b in x[1]) + "".join(x[2])
            elif mode == "pickle_zstd": ctx = pre[x[0]].decode() + "".join(x[1])
            else: ctx = pre[x[0]].decode() + "".join(dec(b).decode() for b in x[1])
            lr.append(time.perf_counter_ns() - t0)
            b = ctx.encode(); h.update(b); rb += len(b); del ctx, b
        elif op == "drop":
            if mode == "arena": A.drop_session(S.pop(s))
            else: del S[s]
        elif op == "done":
            if mode == "arena": A.freeze(S[s])
            elif mode in ("zsess1", "zsess3"):
                x = S[s]; whole = b"".join(D.decompress(b) for b in x[1]) + "".join(x[2]).encode()
                x[1] = [C.compress(whole)]; x[2] = []; x[3] = 0; del whole
            elif mode == "pickle_zstd":
                x = S[s]; x[2] = C.compress(pickle.dumps(x[1], protocol=5)); x[1] = []
        e = None
if mode == "arena": A.compact()
import gc, ctypes; gc.collect(); ctypes.CDLL("libc.so.6").malloc_trim(0)
r1 = rss(); h1 = hwm()
def gs(o):
    if isinstance(o, (bytes, str)): return sys.getsizeof(o)
    if isinstance(o, list): return sys.getsizeof(o) + sum(gs(y) for y in o)
    return sys.getsizeof(o)
if mode == "arena": stored = A.stats()["physical_bytes"]
else:
    seen = set(); stored = 0
    def walk(o):
        global stored
        if id(o) in seen: return
        seen.add(id(o))
        if isinstance(o, list):
            stored += sys.getsizeof(o)
            for y in o: walk(y)
        elif isinstance(o, (bytes, str)): stored += sys.getsizeof(o)
    for v in S.values(): walk(v)
    for v in pre.values(): walk(v)
    if cdict is not None: stored += 112640
r2 = r1
if mode != "arena" and os.environ.get("RELOCATE") == "1":
    blob = pickle.dumps((S, pre), protocol=5); S = None; pre = None; gc.collect(); ctypes.CDLL("libc.so.6").malloc_trim(0)
    S, pre = pickle.loads(blob); del blob; gc.collect(); ctypes.CDLL("libc.so.6").malloc_trim(0)
    r2 = rss()
# final read of every context (already frozen): latency of reading a cold session
hf = blake3(); logical = 0; lf = []
for k in sorted(S):
    x = S[k]; t0 = time.perf_counter_ns()
    if mode == "arena": b = A.read_context(x)
    elif mode == "py_copies": b = "".join(x).encode()
    elif mode in ("zsess1", "zsess3"): b = pre[x[0]] + b"".join(D.decompress(f) for f in x[1]) + "".join(x[2]).encode()
    elif mode == "pickle_zstd":
        body = "".join(pickle.loads(D.decompress(x[2]))) if x[2] is not None else ""
        b = pre[x[0]] + (body + "".join(x[1])).encode()
    else: b = pre[x[0]] + b"".join(dec(f) for f in x[1])
    lf.append(time.perf_counter_ns() - t0)
    hf.update(b); logical += len(b)
rm, r99 = pct(lr); am, a99 = pct(la); fm, f99 = pct(lf)
print(json.dumps({"mode": mode, "sessions": len(S), "logical": logical, "rss_delta": r1 - r0, "stored_bytes": stored, "rss_relocated": r2 - r0, "hwm_delta": h1 - h0,
    "read_mean_us": round(rm / 1000, 1), "read_p99_us": round(r99 / 1000, 1), "append_mean_us": round(am / 1000, 2), "append_p99_us": round(a99 / 1000, 2),
    "cold_read_mean_us": round(fm / 1000, 1), "cold_read_p99_us": round(f99 / 1000, 1),
    "reads": len(lr), "reads_digest": h.hexdigest()[:16], "final_digest": hf.hexdigest()[:16], "load_start": load0,
    "load_end": " ".join(open("/proc/loadavg").read().split()[:3]), "elapsed_s": round(time.time() - T0, 1)}))
