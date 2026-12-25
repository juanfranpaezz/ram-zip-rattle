# Genera objetos JSON aleatorios (anidados, tabulares, strings raros) y los codifica con ctxarena.to_toon
import json, random, sys, ctxarena
random.seed(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
WORDS = ["a", "hola mundo", "x:y", "", " lead", "trail ", "-dash", "true", "null", "42", "3.14", "007", "comma,here", 'q"uote', "back\\slash", "line\nbreak", "tab\t", "ñandú", "emoji 🚀", "[br]", "{c}", "user_12@example.com", "2026-12-24T10:00:00Z", "#hash", "a b c"]
KEYS = ["id", "name", "user_name", "plan", "x.y", "with space", "1st", "_k", "ok", "score", "tags", "meta", "élan", "a-b"]
def prim():
    t = random.random()
    if t < .35: return random.choice(WORDS)
    if t < .55: return random.randint(-10**6, 10**12)
    if t < .7: return round(random.uniform(-1000, 1000), random.randint(0, 4))
    if t < .8: return random.choice([True, False])
    if t < .85: return None
    return "".join(random.choice("abc xyz:,-") for _ in range(random.randint(0, 8)))
def val(d):
    t = random.random()
    if d > 3 or t < .45: return prim()
    if t < .65:
        keys = random.sample(KEYS, random.randint(1, 5))
        return [{k: prim() for k in keys} for _ in range(random.randint(1, 6))]  # tabular
    if t < .8: return [val(d + 1) for _ in range(random.randint(0, 5))]
    return {k: val(d + 1) for k in random.sample(KEYS, random.randint(0, 5))}
out = open(sys.argv[1], "w")
for i in range(int(sys.argv[3]) if len(sys.argv) > 3 else 3000):
    o = val(0) if random.random() < .2 else {k: val(1) for k in random.sample(KEYS, random.randint(1, 6))}
    out.write(json.dumps({"json": json.dumps(o, ensure_ascii=False), "toon": ctxarena.to_toon(o)}, ensure_ascii=False) + "\n")
