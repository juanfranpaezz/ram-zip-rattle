# prototype/ — first Rust prototype (24/12/2026)

An in-memory store that keeps data as blocks, with the ZIP-like ingredients tried one by one:

- `src/store.rs`: fixed-size blocks, blake3 dedup of identical blocks, per-block compression (none / lz4 / zstd / zlib), copy-on-write per block, small hot cache of decompressed blocks.
- `src/arena.rs`: agent-context arena (content-defined chunking or fixed blocks, dedup, zstd/lz4, hot tail, per-physical-block cache).
- `src/records.rs`: "intermediate state" idea, one compressed record at a time (zstd with a dictionary, and FSST).
- `src/main.rs`: dataset generators and benchmark modes (`whole`, `cdc`, `rss`, `bench`, `zipf`, `records`, `arena`).

There is no byte-level LZ77 back-reference across blocks: the "pointer to something already seen" is block dedup (a logical block points at a shared physical block). Byte-level back-references inside a block are left to the compressor (lz4/zstd/zlib are LZ77 + entropy coding).

## Data

- `logs`, `json`, `random`, `agents_packed`, `agents_aligned`: generated (see `src/main.rs`).
- `text` and the `agents_*` datasets read `data/corpus.txt` (300 MB of Rattle repository text). Rebuild it with `scripts/make_corpus.sh` (needs a Rattle checkout).
- The TOON comparison uses `toon/gen.mjs` (same 200,000 API-like records written as JSON, pretty JSON, JSONL and TOON) and `toon/tokens.py` (tiktoken counts).

## Reproduce

```sh
cargo build --release
RATTLE_TREE=/path/to/rattle scripts/make_corpus.sh     # from the repo root; only for text/agents datasets
scripts/run_all.sh          # round 1 -> results/raw.jsonl (results.csv is the same data as CSV)
(cd toon && npm install && node gen.mjs && python3 tokens.py ../../data/api.json ../../data/api.pretty.json ../../data/api.toon)
scripts/run_v2.sh           # round 2 -> results/v2.jsonl
python3 scripts/planner.py # offline policy planner -> results/planner.json
```

`results/v2_rss.jsonl` repeats some arena runs without the shadow copy used for verification, so RSS reflects the store alone.

## What it showed

- Compression does most of the saving. Dedup helps a lot only when repeated content lands on the same block boundaries (`agents_aligned`), and almost nothing when it does not (`agents_packed`).
- Every read of a compressed block decompresses it: random 64 B reads went from tens of ns to thousands of ns.
- Random edits recompress the touched block (copy-on-write if it is shared).
- The offline planner did not beat the default policy in a way that mattered (see the top-level README).
