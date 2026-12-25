import pyarrow.parquet as pq, collections, sys
for f in ["data/nebius-00000.parquet", "data/swegym-oh-00000.parquet"]:
    t = pq.read_table(f); print(f, t.num_rows, t.schema.names)
    rows = t.slice(0, 300).to_pylist()
    r = rows[0]
    if "trajectory" in r:
        tr = r["trajectory"]; print(" turns", len(tr), collections.Counter(x["role"] for x in tr))
        print(" keys", list(tr[0].keys())); print(" sys_prompt len", [len(x.get("system_prompt") or "") for x in tr[:3]], "text lens", [len(x["text"] or "") for x in tr[:6]])
        print(" first text:", repr((tr[0]["text"] or "")[:200])); print(" 2nd:", repr((tr[1]["text"] or "")[:200]))
        sp = collections.Counter((x["trajectory"][0].get("system_prompt") or "")[:200] for x in rows); print(" distinct sys prompts(first200) in 300:", len(sp))
        ids = collections.Counter(x["instance_id"] for x in rows); print(" instances", len(ids), "max attempts", max(ids.values()))
        print(" models", collections.Counter(x["model_name"] for x in rows).most_common(4))
    else:
        m = r["messages"]; print(" msgs", len(m), collections.Counter(x["role"] for x in m)); print(" sys len", len(m[0]["content"] or ""), "tools", len(r["tools"]))
        print(" roles seq", [x["role"] for x in m[:8]]); print(" user0", repr(m[1]["content"][:200]))
        ids = collections.Counter(x["instance_id"] for x in rows); print(" instances", len(ids), "max attempts", max(ids.values()))
        sp = collections.Counter(x["messages"][0]["content"][:300] for x in rows); print(" distinct sys:", len(sp))
