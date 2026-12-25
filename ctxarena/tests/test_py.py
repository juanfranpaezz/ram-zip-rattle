"""Fuzz de los bindings Python contra un modelo en Python (bytes). Uso: python tests/test_py.py [ops]"""
import random, sys, ctxarena
def run(seed, ops, **pol):
    r = random.Random(seed); a = ctxarena.Arena(**pol); m = {}; pre = []
    voc = [b"<user>\n", b"hola ", b"{\"id\":1}", b"\xc3\xb1", b"x" * 5000, bytes(range(256))]
    for i in range(ops):
        ids = sorted(m); k = r.random()
        if not ids or k < .08:
            if pre and r.random() < .5: p, b = r.choice(pre); s = a.create_session(p); m[s] = bytearray(b)
            else: s = a.create_session(); m[s] = bytearray()
        else:
            s = r.choice(ids)
            if k < .4: d = b"".join(r.choice(voc) for _ in range(r.randint(0, 12))); assert a.append(s, d) == len(m[s]) + len(d); m[s] += d
            elif k < .45: a.append_message(s, "tool", {"items": [{"id": j, "v": "a b"} for j in range(3)]}, toon=True); m[s] += b"\n<tool>\nitems[3]{id,v}:\n  0,a b\n  1,a b\n  2,a b"
            elif k < .55 and m[s]: off = r.randrange(len(m[s])); n = r.randint(1, min(3000, len(m[s]) - off)); d = bytes(r.randrange(256) for _ in range(n)); a.edit(s, off, d); m[s][off:off + n] = d
            elif k < .6: n = r.randint(0, len(m[s])); a.truncate(s, n); del m[s][n:]
            elif k < .68: f = a.fork(s); m[f] = bytearray(m[s])
            elif k < .74: a.drop_session(s); del m[s]
            elif k < .78: a.freeze(s)
            elif k < .9: assert a.read_context(s) == bytes(m[s])
            elif k < .96: L = len(m[s]); off = r.randint(0, L); n = r.randint(0, L - off); assert a.read_range(s, off, n) == bytes(m[s][off:off + n])
            elif k < .98: b = bytes(r.choice(voc)) * r.randint(1, 4); pre.append((a.register_prefix(b), b))
            else: a.freeze_idle(r.randint(0, 30)); a.compact()
        if i % 200 == 0:
            a.check(); assert a.stats()["logical_bytes"] == sum(len(v) for v in m.values())
    for s, v in m.items(): assert a.read_context(s) == bytes(v)
    # errores mapeados a excepciones Python
    for bad in (lambda: a.read_context(10**9), lambda: a.drop_prefix(10**9)):
        try: bad(); raise SystemExit("deberia fallar")
        except KeyError: pass
    if m:
        s = next(iter(m))
        try: a.read_range(s, 0, len(m[s]) + 1); raise SystemExit("deberia fallar")
        except IndexError: pass
    for s in list(m): a.drop_session(s)
    for p, _ in pre: a.drop_prefix(p)
    a.check(); assert a.stats()["unique_blocks"] == 0
ops = int(sys.argv[1]) if len(sys.argv) > 1 else 5000
pols = [{}, {"codec": "lz4", "cdc": False}, {"codec": "none", "dedup": False, "block_size": 512}, {"codec": "zstd3", "block_size": 128, "cache_mb": 0.05}]
n = 0
for p in pols:
    for seed in range(5): run(seed, ops, **p); n += ops
print("PY_FUZZ_OK politicas=%d ops=%d" % (len(pols), n))
