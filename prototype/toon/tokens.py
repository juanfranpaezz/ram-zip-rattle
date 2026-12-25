# Cuenta tokens con tiktoken (o200k_base y cl100k_base) sobre archivos completos
import sys, json, tiktoken
out = {}
for enc_name in ["o200k_base", "cl100k_base"]:
    enc = tiktoken.get_encoding(enc_name)
    for p in sys.argv[1:]:
        t = open(p, encoding="utf-8").read()
        out[f"{p}:{enc_name}"] = len(enc.encode(t, disallowed_special=()))
print(json.dumps(out))
