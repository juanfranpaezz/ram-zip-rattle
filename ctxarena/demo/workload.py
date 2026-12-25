"""Carga sintetica de un orquestador de agentes (compartida por demo y planificador)."""
import json, os, random, bisect

CORPUS = os.environ.get("CORPUS", os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "data", "corpus.txt"))

def load_corpus(n=20_000_000):
    with open(CORPUS, "rb") as f:
        return f.read(n).decode("utf-8", "replace")

def roles(corp, rng):
    out = []
    for k in range(3):
        o = len(corp) // 5 * (k + 1)
        tools = [{"name": f"tool_{k}_{i}", "description": corp[(p := rng.randrange(len(corp) - 300)):p + 200].replace("\n", " "),
                  "parameters": {"type": "object", "properties": {"query": {"type": "string"}, "limit": {"type": "integer", "default": 20}}, "required": ["query"]}}
                 for i in range(12)]
        out.append("<system>\n" + corp[o:o + 12000] + "\n<tools>\n" + json.dumps(tools, ensure_ascii=False, separators=(",", ":")))
    return out

def zipf_cdf(n, s=0.9):
    w = [1 / (k ** s) for k in range(1, n + 1)]; t = sum(w); a = 0; c = []
    for x in w: a += x / t; c.append(a)
    return c

def pick(cdf, rng):
    return min(bisect.bisect_left(cdf, rng.random()), len(cdf) - 1)

def tool_result(rng, idc):
    k = rng.randint(5, 40); plans = ["free", "pro", "team"]; items = []
    for j in range(k):
        u = rng.randrange(50000)
        items.append({"id": idc + j, "user_name": f"user_{u}", "user_email": f"user_{u}@example.com", "plan": rng.choice(plans),
                      "created_at": f"2026-{rng.randint(1,12):02d}-{rng.randint(1,28):02d}T{rng.randrange(24):02d}:{rng.randrange(60):02d}:00Z",
                      "score": round(rng.uniform(0, 100), 3), "active": rng.random() < .5, "source": "api", "version": 3})
    return {"items": items}, idc + k

def turn(rng, corp, idc):
    o1 = rng.randrange(len(corp) - 900); o2 = rng.randrange(len(corp) - 2100)
    user = corp[o1:o1 + rng.randint(100, 800)]
    tr, idc = tool_result(rng, idc)
    asst = corp[o2:o2 + rng.randint(200, 2000)]
    return [("user", user), ("tool_result", tr), ("assistant", asst)], idc
