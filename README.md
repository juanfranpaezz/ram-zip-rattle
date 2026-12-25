# RAM-ZIP + Rattle: I tested my own memory idea against real agent trajectories, and a simple baseline won

**Juan Francisco Paez** · GitHub [juanfranpaezz](https://github.com/juanfranpaezz)

The idea: manage data in RAM the way ZIP/DEFLATE does, with compression, deduplication and references to blocks already seen, so programs use much less memory and edits stay organized, with AI agents choosing how the data is laid out. Then write the core in [Rattle](https://github.com/anthropics/rattle) (Anthropic's research language, December 2026, with `requires`/`ensures` contracts checked by AnTT) so an AI can write it and have it verified.

This repository is the record of testing that idea: prototypes, measurements on synthetic and real data, a simple baseline that beat it, the paths that were dropped, and a verified model of the refcount and copy-on-write core in Rattle. It is a research and engineering exercise, not a product.

## TL;DR

- **I tested my own idea against real agent trajectories and a simple baseline. The simple baseline won on bytes and on speed.** On real SWE-agent trajectories (`nebius_full`: 6,670 sessions, 370.9 MiB of context), compressing each whole session with zstd level 1, with no dedup, stored **56.7 MiB vs 95.7 MiB** for my arena (ctxarena: content-defined 4 KiB blocks, dedup, per-block zstd1, freeze), and its full-context hot reads averaged **16.8 µs vs 52.3 µs**. It stored fewer bytes on all 4 datasets (1.2x–1.8x fewer). Both produce byte-identical reads (same blake3 digest). Source: `real-trajectories/results/baselines.jsonl`.
- **Why:** zstd over a whole session sees the repetition inside that session, which is most of what repeats in agent trajectories. Independent 4 KiB blocks, each compressed on its own, miss it. Block dedup, the ZIP-like "reference to a block already seen", saved only **6.5%** of the bytes without compression and **9.7%** on top of per-block zstd (`real-trajectories/results/real.jsonl`, ablation rows).
- **The RSS headline needs context.** ctxarena used **1.7x–3.2x less RSS** than Python sessions that each hold their own copy, but that is the weakest baseline, and much of the gap is Python heap fragmentation, not compression. When the baseline's state is serialized and reloaded (removing fragmentation), zstd per session needs **84.5 MiB vs 136.9 MiB** RSS for ctxarena on `nebius_full`.
- **What ctxarena still offers:** random-access `read_range`, `edit` and `truncate` with copy-on-write per block, zero-copy forks that keep sharing after freezing, and compact off-heap storage that does not fragment the Python heap. Agent contexts that are only appended to and read whole rarely need the first two.
- **Rattle:** a **verified model of refcount + copy-on-write** with `u64` blocks (not ctxarena, which is not verified). Proved: refcount equals the number of references (type invariant), read-after-write, writes and frees leave every other block unchanged, `free_all` leaves 0 live blocks. Negative tests: the unmodified code passes and **6 of 6 planted bugs are rejected**. With 8-byte blocks it proves the logic but saves no RAM.
- **Rattle compiler:** built from source at commit `3237c149`; its bootstrap stages 4 and 5 produced a byte-identical binary (sha256 `f33002fb…57e0`). See `rattle-port/README.md`.
- **Most of the mechanism already exists:** zram, zswap, macOS and Windows memory compression, KSM, compressed pointers, hash-consing, prefix caching (for example vLLM).

## What already exists, and what was tried

| Existing technique | What it does |
|---|---|
| zram, zswap (Linux) | compress pages in RAM / in the swap path, transparent to the program |
| macOS and Windows memory compression | compress inactive memory inside the OS |
| KSM (Linux) | merge identical pages, copy-on-write |
| Compressed pointers, hash-consing | smaller references; share identical immutable values |
| Prefix caching (e.g. vLLM) | share the common prefix of requests |
| LZ77 / DEFLATE | byte-level back-references inside a compressed stream |

What this project tried on top: do it **at the application level, per agent context**, so the layout can exploit structure the OS cannot see (same system prompt, forks of the same task, idle sessions), and have a policy choose block size, codec and cache. The "reference to something seen before" here is **block dedup**: a logical block points to a shared physical block. Byte-level LZ77 back-references live inside each compressed block, done by lz4/zstd/zlib.

Honest assessment: the combination is an engineering arrangement of known techniques. The measurements below show where it helps and where it does not.

## Method

Hypothesis → cheap measurement → keep or drop.

1. **Prototype** (`prototype/`): block store in Rust, 256 MiB datasets, ratio, RSS, read and edit latency.
2. **Model proofs** (`model-proofs/`): the copy-on-write and dedup rules stated and checked in AnTT.
3. **Library** (`ctxarena/`): the arena as a Rust crate with Python bindings, synthetic orchestrator workload.
4. **Real data** (`real-trajectories/`): the same library replayed on real agent trajectories.
5. **Rattle** (`rattle-port/`): build the compiler, then port the refcount and copy-on-write core and prove it.
6. **Baseline** (`real-trajectories/baselines.py`): the same replay against simple zstd/zlib stores without dedup. It won (see below).

### Paths that were dropped or corrected

| Path | What happened |
|---|---|
| LZ77-style back-references with random edits | Byte-level back-references point into earlier data, so changing that data invalidates or complicates them. The prototype uses block dedup instead: an edit decompresses the touched block, and on write-back stores the new content as a new physical block, leaving a shared old block untouched (copy-on-write). Random 64 B reads: 7,684 ns with zstd1 + dedup vs 35 ns for a plain `Vec` (logs, 4 KiB blocks). Random edits of 1–256 B: 25,413 ns vs 2,395 ns uncompressed. The design moved to append-mostly agent contexts, where sharing survives. |
| Block dedup + per-block compression | Against zstd over each whole session, with no dedup, ctxarena stored more bytes on all 4 real datasets and read more slowly. Dedup added 6.5% (uncompressed) and 9.7% (on top of zstd). The per-block design is kept only for random-access edits and forks. |
| Synthetic 5.7x | On the synthetic Python demo, ctxarena used 96.5 MiB vs 554.8 MiB for per-session copies (5.7x), but 172.0 MiB when Python shared string objects (1.8x). On real trajectories the gain over copies was 1.7x–3.2x, and a simple zstd-per-session baseline beat ctxarena (see below). |
| Offline planner ("agent" choosing the policy) | With an SLO of "p99 ≤ 3x the uncompressed baseline", 0 of 48 candidates qualified. With p99 ≤ 1000 µs, all 48 qualified and it picked zstd1. In the library, the planner picked zstd3; in the demo that used 96.8 MiB vs 96.5 MiB for the default zstd1. No useful gain over the default. |
| Internal size estimate vs RSS | The arena's own accounting said 29.3 MiB while RSS was 96.5 MiB, because glibc keeps freed temporary read buffers. With `MALLOC_MMAP_THRESHOLD_=131072`, RSS was 47.0 MiB (Python shared 124.5, copies 507.3). RSS depends on the allocator, so all comparisons use RSS measured per process. |

## Key results

All numbers come from the result files in this repository. Machine: 8 vCPU, 16 GiB. RSS = process RSS after minus before, one process per mode.

### Prototype, 256 MiB per dataset (`prototype/results/results.csv`)

| dataset | RSS ratio, lz4 + dedup | RSS ratio, zstd1 + dedup |
|---|---|---|
| logs | 2.77x | 4.25x |
| json | 3.13x | 4.82x |
| text | 2.09x | 2.79x |
| agents, packed | 1.98x | 2.73x |
| agents, padded to 4 KiB boundaries | 10.3x | 13.36x |
| random bytes | 0.98x | 0.97x |

Dedup pays off only when repeated content starts at the same block offsets (aligned vs packed agents). Incompressible data gets slightly bigger.

### ctxarena, synthetic workload (`ctxarena/results/`)

Rust benchmark, 1,500 sessions, 30,000 turns, mean of 3 seeds:

| mode | RSS MiB | full-context read, mean / p99 |
|---|---|---|
| plain `Vec<u8>` (JSON) | 227.2 | 5.6 / 9.2 µs |
| arena (CDC + dedup, zstd1) | 91.1 | 186 / 669 µs |
| + registered prefix | 82.9 | 164 / 397 µs |
| + freeze idle sessions | 54.9 (4.1x) | 168 / 408 µs |
| same, lz4 | 72.3 (3.1x) | 58 / 139 µs |

Python demo, 500 agents, 20,000 turns, seed 2026: shared strings 172.0 MiB, per-session copies 554.8 MiB, ctxarena zstd1 96.5 MiB, ctxarena lz4 107.5 MiB.

Correctness: fuzz test against a model, 3.6 M operations (200 seeds), 0 errors (`ctxarena/results/fuzz_200seeds.log`). Mutation check (`ctxarena/scripts/mutants.sh`): 4 of 4 planted bugs (fork without incref, edit without release, release that keeps the index entry, truncate off by one) make the fuzz test fail, and the unmodified code passes (`ctxarena/results/mutants/`). Python bindings fuzzed with 100k operations (figure from `ctxarena/README.md`).

Dedup trusts blake3 truncated to 128 bits plus the block length; it does not compare bytes on a hash match.

### The baseline that won: zstd per session, no dedup (`real-trajectories/results/baselines.jsonl`)

Same event stream and the same full-context read before every assistant turn as the ctxarena replay. In every baseline the system prompt is stored once and forks share references, as in the arena. "Stored" is ctxarena's `physical_bytes`, or for the baselines the `sys.getsizeof` sum of what is kept (shared objects counted once). "Relocated" = the baseline's state serialized, freed and reloaded in the same process, which removes heap fragmentation. One run per mode, 25/12/2026, load average 1.1–3.4 on 8 vCPU (recorded per line).

`nebius_full` (6,670 sessions, 370.9 MiB logical), MiB and µs:

| mode | stored | RSS as is | RSS relocated | hot read mean / p99 | cold read mean |
|---|---|---|---|---|---|
| Python, copy per session | 397.2 | 439.3 | 450.5 | 5.4 / 31.7 | 15.0 |
| **ctxarena, zstd1 + freeze** | **95.7** | **136.9** | n/a (off-heap) | 52.3 / 182.8 | 71.9 |
| zstd1 per message | 160.2 | 387.5 | 213.3 | 195.6 / 1,044 | 160.6 |
| zstd3 per message + trained dictionary | 117.7 | 376.9 | 166.9 | 116.9 / 452.9 | 102.1 |
| zlib 6 per message | 151.4 | 180.5 | 204.3 | 354.7 / 1,339.2 | 379.5 |
| **zstd1 per session** | **56.7** | 371.0 | **84.5** | **16.8 / 97.7** | 30.9 |
| pickle + zstd1 when the session ends | 57.6 | 373.6 | 86.9 | 7.3 / 40.1 | 51.9 |

Other datasets, stored MiB / RSS (ctxarena as is, baselines relocated):

| dataset | ctxarena | zstd1 per session | pickle + zstd1 |
|---|---|---|---|
| nebius_single | 19.4 / 30.9 | 10.8 / 19.8 | 11.0 / 21.1 |
| swegym_full | 24.7 / 37.4 | 20.6 / 27.9 | 20.8 / 28.5 |
| swegym_single | 3.0 / 7.0 | 2.3 / 6.0 | 2.3 / 6.0 |

Reading it:
- zstd per session stores 1.2x–1.8x fewer bytes than ctxarena on every dataset and reads about 3x faster, because the active session stays in clear and a finished session is one zstd frame.
- As measured (no relocation), ctxarena's RSS is still about 2.7x lower than the baselines on `nebius_full` (136.9 vs 371.0 MiB). That comes from compact Rust buffers vs a fragmented Python heap, not from dedup or compression.
- Limits of the baseline: while running, the active session keeps up to 64 KiB in clear; recompressing at session end costs CPU (the whole run still took 10.2 s vs 17.8 s for ctxarena). Zstd per session loses fork sharing after recompression and is still smaller. Full table for all modes and datasets: `real-trajectories/results/baselines_summary.md`.

### Real agent trajectories (`real-trajectories/results/summary.md`)

Mean of 3 repetitions, RSS in MiB. Datasets: nebius/SWE-agent-trajectories (CC-BY-4.0) and SWE-Gym/OpenHands-Sampled-Trajectories (no license declared; measurement only).

| dataset | sessions | Python copies | Python shared | arena zstd1 + freeze (Python) | gain vs copies | gain vs shared |
|---|---|---|---|---|---|---|
| nebius_full | 6,670 | 434.7 | 377.8 | 142.4 | 3.05x | 2.65x |
| nebius_single | 1,213 | 89.4 | 83.7 | 34.8 | 2.57x | 2.41x |
| swegym_full | 2,019 | 114.0 | 100.2 | 42.5 | 2.68x | 2.36x |
| swegym_single | 373 | 13.2 | 11.6 | 7.7 | 1.71x | 1.51x |

These gains are against Python baselines, the weakest comparison. Against zstd per session, see the table above.

Where the savings come from (estimated physical bytes, one technique added per step):

| dataset | nothing | +prefix | +fork | +dedup | +zstd1 | +freeze | share from compression (zstd + freeze) |
|---|---|---|---|---|---|---|---|
| nebius_full | 402.0 | 398.1 | 370.1 | 346.0 | 149.2 | 95.7 | 82% |
| nebius_single | 80.5 | 74.9 | 74.9 | 69.5 | 28.8 | 19.4 | 82% |
| swegym_full | 110.3 | 109.5 | 98.8 | 86.5 | 36.2 | 24.7 | 72% |
| swegym_single | 12.1 | 10.2 | 10.2 | 10.1 | 4.8 | 3.0 | 79% |

Correctness: in all 200 runs, the blake3 hash of all reads and final contexts is identical within each dataset, and invariants held.

**Latency caveat:** this run (25/12/2026, 00:29–00:42 ART) shared the machine with the Rattle bootstrap (load average 4.4–7.8 on 8 vCPU, recorded per line). Treat its latency numbers as indicative only.

### TOON vs JSON (`prototype/results/toon_gen.json`, `toon_tokens.json`)

Same 200,000 records: JSON 36,392,410 bytes, pretty JSON 52,792,418, TOON 17,592,482. Tokens (o200k_base): JSON 12,390,856, TOON 7,990,875. TOON helps when the context is sent to a model or stored as text; it is a format choice, not memory management.

## Rattle

### Building the compiler

The Rattle compiler was built from source at commit `3237c1496bb7566637d2bacf51c67d8c984d4e56`. Stages 4 and 5 of the bootstrap produced the same binary, sha256 `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0`. Build commands: `rattle-port/README.md`.

### A verified model of refcount + copy-on-write in Rattle (`rattle-port/`)

This is a separate, small model of the core logic, not ctxarena: `u64` blocks, linear search, no compression, no chunking, no hash index, no prefixes, no forks. Nothing in ctxarena is verified.

Model: `slots[i]` is 0 or a pointer to physical block `p`; `phys[p]` holds the content; `refs[p]` is its refcount. A write reuses a live physical block with the same content (dedup), otherwise a free one, otherwise appends. A physical block with references is never overwritten.

Proved (the build fails if a proof does not go through):

- type invariant of `Store`: `refs[p]` equals the number of slots pointing to `p` (no leaks, no double free); every pointer is in range; one refcount per physical block;
- `write(i, v)` then `read(i)` returns `v`;
- `write(i, v)` and `free(i)` leave every other logical block unchanged;
- `free_all` sets every slot to empty and leaves 0 live physical blocks.

Checks on the proofs:

- **Negative tests (`rattle-port/scripts/negative.sh`, logs in `rattle-port/results/negative/`):** the unmodified code passes (control, exit 0), and 6 of 6 planted bugs are rejected (exit 1):
  - `write` also clears slot i+1: caught by the high-level frame property of `write` (`returns-clause-others`);
  - `relink` drops the reference of the new block instead of the old one (a leak), with the proofs untouched: the hand proof of the refcount invariant no longer type-checks;
  - `alloc` writes into physical block 0 instead of the free block: the hand proof of `alloc` (copy-on-write) no longer type-checks;
  - `take_ref` adds 2, and `find_free` returns a block that has references: caught by the local contracts of those helpers, which restate their code, not by the global invariant;
  - `read` without its bounds precondition: an out-of-range access.
  An earlier leak test removed the hand proofs of `relink` and was rejected, but the correct code without those proofs is rejected with the same goal, so it proved nothing. It was replaced; the script keeps that case as a diagnostic (`ctl_no_relink_proof`). The prover reports "cannot prove", not "false", as any verifier does.
- **Differential test:** random operations (60% write, 10% free, 30% read) against a `Vec<u64>`: 2,000,000 ops for N = 4,096 and N = 1,048,576, 1,000,000 ops for N = 65,536, zero differences. `live` equalled the number of distinct live values in every run.
- **Same naive algorithm in Rust** (median of 3, ns/op, `rattle-port/results/bench.txt`): reads 3, 3 and 7 ns in both; writes 125 vs 100, 1,717 vs 1,407, and 58 vs 60 ns. Both sides run the same linear-search algorithm, so this only says the Rattle compiler adds little or no cost here; it is not a performance result.
- **Proof checking cost:** 2.7–3.0 s per build, theorem step 2.35–2.41 s, peak 714–716 MiB.

Trusted base and limits:

- **Blocks are `u64`.** What is proved is the pointer and refcount logic, which does not depend on block size. With 8-byte blocks, dedup cannot save memory. Byte blocks (e.g. 4 KiB) would need proofs over `Vec<u8>`, not done.
- **Dedup search is linear** in the number of physical blocks; the Rust prototype uses a blake3 hash index.
- **No compression.** Rattle's verified zlib was not connected; it needs byte blocks.
- **"No two live physical blocks have the same content"** is measured, not proved.
- **Nothing of ctxarena is verified.** The model shares the refcount and copy-on-write rules, not the code.
- **Trusted:** Rattle's front end (source to MIR) and the `rattle` binary itself, which links AnTT and musl; the bootstrap is not verified. The benchmark program is compiled with `proved = False`.

## When it is useful, and when it is not

**Useful**
- For plain agent contexts (append, read whole), use the simpler design: keep the active session in clear and compress each finished session as one zstd frame. It beat ctxarena here.
- ctxarena's per-block design fits when contexts need random-access reads, in-place edits or truncation, or many forks that keep sharing, inside one process that should not fragment the Python heap.
- As a portfolio piece: hypothesis, measurement, dropped paths, and proofs in a new verification language.

**Not useful**
- Data read millions of times per second, or latency-critical random access.
- Incompressible data, or workloads with frequent random in-place edits.
- Replacing OS compression: for whole-system memory, zram/zswap/KSM already do this transparently.
- Block dedup on agent trajectories: under 10% here.
- The Rattle port as a memory saver: it proves logic on `u64` blocks only.

## Repository layout

```
prototype/          Rust prototype, round 1–2 scripts and results, TOON comparison, planner
model-proofs/       AnTT model of copy-on-write + dedup, and a negative proof
ctxarena/           library (Rust + PyO3), tests, synthetic benchmarks, orchestrator demo
real-trajectories/  replay on real agent trajectories, download script, sha256s, results
rattle-port/        verified refcount + copy-on-write model in Rattle, negative tests, Rust reference, benchmarks
```

Not included: the Rattle repository, toolchains, build outputs, datasets and generated corpora.

## Reproduce

```sh
# Rust parts (stable or nightly)
(cd prototype && cargo build --release && ./target/release/ramzip bench logs lz4 4096 1 64 20000)
(cd ctxarena && cargo test --release && ./scripts/mutants.sh)

# Synthetic text corpus (needs a Rattle checkout)
RATTLE_TREE=/path/to/rattle prototype/scripts/make_corpus.sh

# Real trajectories and baselines (see real-trajectories/README.md for building the event streams)
real-trajectories/download_data.sh
PY=/path/to/python-with-ctxarena real-trajectories/run_baselines.sh

# Rattle parts: clone github.com/anthropics/rattle at 3237c149 and bootstrap it (see rattle-port/README.md)
export RATTLE_TREE=/path/to/rattle
(cd model-proofs/contract && ../../rattle/antt/target/release/antt check --no-cache src)
(cd rattle-port && ./sync.sh build //ramzip/store:blockstore && ./scripts/negative.sh)
```

Each folder has its own README with exact commands.

## Audit

After the first version, an independent audit was run on the same machine: it re-measured the main claims, added the simple baselines and reviewed the proofs and negative tests. I re-ran its checks before changing anything here. What changed:

- added the zstd/zlib baselines without dedup (`real-trajectories/baselines.py`); the simple per-session baseline beat ctxarena on bytes and speed, and the framing of this README changed to say so;
- the Rattle part is described as a verified model of refcount + copy-on-write with `u64` blocks, not as a verified store;
- the leak negative test was invalid (the correct code without the removed proofs failed the same way); it was replaced by valid planted bugs, and a passing control was added;
- the ctxarena "4/4 injected bugs" claim had no script or log; it is now `ctxarena/scripts/mutants.sh` with its logs;
- "same speed as Rust" was dropped: both sides run the same naive algorithm;
- stale lines saying Rattle was not used were fixed;
- derived events from the SWE-Gym/OpenHands dataset (no license declared) are not included; only download and derivation scripts and aggregate results are.

## License

Apache-2.0 (see `LICENSE`). Dataset attribution and terms: see `NOTICE`.

## Resumen en español

- La idea era manejar la RAM como un ZIP: comprimir, no repetir bloques y apuntar a lo ya visto. Gran parte de eso ya existe (zram, zswap, KSM, compresión de memoria en macOS y Windows).
- Puse a prueba mi propia idea con trayectorias reales de agentes y contra una línea base simple, y la línea base ganó. Comprimir cada sesión entera con zstd, sin dedup, guardó 56,7 MiB contra 95,7 MiB de mi arena en el dataset más grande, y leyó unas 3 veces más rápido (16,8 contra 52,3 µs). Ganó en los 4 datasets.
- El motivo: zstd sobre la sesión entera ve lo que se repite dentro de la sesión, y los bloques de 4 KiB comprimidos por separado lo pierden. La dedup aportó solo entre 6,5 % y 9,7 %.
- El 1,7x a 3,2x menos RAM es contra copias por sesión en Python, la línea base más débil, y buena parte viene de la fragmentación del heap de Python. Reubicando, zstd por sesión usa 84,5 MiB contra 136,9 de la arena.
- Lo que la arena sí da: leer un rango, editar y truncar con copy-on-write, forks sin copiar y almacenamiento compacto fuera del heap de Python.
- En Rattle hice un modelo verificado del conteo de referencias y del copy-on-write, con bloques de 8 bytes. No es la arena. Quedó demostrado que leer lo escrito devuelve eso mismo, que escribir o liberar no cambia otros bloques, que el refcount es exacto y que liberar todo deja 0 bloques vivos. El código correcto pasa y los 6 bugs plantados se rechazan.
- El compilador de Rattle se compiló desde el código fuente en el commit `3237c149`, y las etapas 4 y 5 del bootstrap dieron un binario idéntico.
- Una auditoría independiente, corrida en la misma máquina, revisó todo. Este README ya incluye sus correcciones.
