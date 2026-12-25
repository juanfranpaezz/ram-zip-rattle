# real-trajectories/ — ctxarena replayed on real agent trajectories (25/12/2026)

The synthetic benchmark in [`../ctxarena/`](../ctxarena/) showed up to 5.7x less RSS than Python sessions that each hold their own copy. This folder repeats the measurement on real software-engineering agent trajectories, replayed as an orchestrator workload.

## Sources (downloaded from Hugging Face without login; local measurement only, not redistributed)

- **nebius/SWE-agent-trajectories** — https://huggingface.co/datasets/nebius/SWE-agent-trajectories — **CC-BY-4.0** (the card notes that model outputs are also governed by the Llama 3.1 license). Files `data/train-0000{0,1,2,3}-of-00012.parquet`, saved as `data/nebius-0000{0..3}.parquet`. SWE-agent on SWE-bench-extra and SWE-bench dev issues.
- **SWE-Gym/OpenHands-Sampled-Trajectories** — https://huggingface.co/datasets/SWE-Gym/OpenHands-Sampled-Trajectories — **the card declares no license**. File `data/train.raw-00000-of-00003.parquet`, saved as `data/swegym-oh-00000.parquet`. OpenHands agent, messages with tool calls.

`data/SHA256SUMS` has the sha256 of the five files used. `download_data.sh` downloads them and checks the sums.

## How each trajectory becomes a workload (`build_events.py`)

- registered prefix = system prompt (OpenHands: system + tools JSON);
- attempts at the same issue = branches: a base session with the messages common to all attempts (real message-by-message comparison), then one fork per attempt;
- 256 concurrent agents, round-robin, real order inside each trajectory; the whole context is read before each assistant turn;
- `*_single` = one attempt per issue (no branches).

`events/*.meta.json` records only aggregate counts of each generated stream. The streams themselves (`events/*.jsonl`, up to 363 MB) are regenerated, not stored. In particular, no content derived from SWE-Gym/OpenHands-Sampled-Trajectories (no license declared) is included: only the scripts that download it and build the streams, and aggregate results.

## Reproduce

```sh
./download_data.sh
python3 -m venv .venv && . .venv/bin/activate && pip install pyarrow blake3 maturin
(cd ../ctxarena && maturin build --release --features python && pip install target/wheels/*.whl)
(cd ../ctxarena && cargo build --release --example replay)
python build_events.py nebius data/nebius-00000.parquet 6670 256 events/nebius_full.jsonl
SINGLE=1 python build_events.py nebius data/nebius-00000.parquet,data/nebius-00001.parquet,data/nebius-00002.parquet,data/nebius-00003.parquet 99999999 256 events/nebius_single.jsonl
python build_events.py swegym data/swegym-oh-00000.parquet 2019 256 events/swegym_full.jsonl
SINGLE=1 python build_events.py swegym data/swegym-oh-00000.parquet 2019 256 events/swegym_single.jsonl
./run_real.sh        # 200 runs -> results/real.jsonl
```

## Results

See `results/summary.md`. Means of 3 repetitions. RSS = VmRSS at the end minus VmRSS at the start, one process per run.

The run was on 25/12/2026, 00:29–00:42 ART, **while the Rattle bootstrap was running on the same machine** (load average 4.4–7.8 on 8 vCPU, recorded on every line). RSS is not affected by that in any known way, but latency numbers from this run should be read with that caveat.

## Baselines (`baselines.py`, `run_baselines.sh`)

The same streams replayed against simple stores without dedup: zstd/zlib per message, zstd over each whole session, pickle + zstd. Results: `results/baselines.jsonl`, tables in `results/baselines_summary.md`.

```sh
PY=/path/to/python-with-ctxarena-zstandard-blake3 ./run_baselines.sh   # 36 runs -> results/baselines.jsonl
```

**The simple baseline won.** zstd1 over each whole session stored fewer bytes than ctxarena on all 4 datasets (`nebius_full`: 56.7 vs 95.7 MiB) and read faster (16.8 vs 52.3 µs mean), with the same digests. Dedup saved 6.5% of bytes without compression and 9.7% on top of per-block zstd.

Headline of the original run: against Python sessions with per-session copies, ctxarena (zstd1 + freeze) used 1.7x–3.05x less RSS; against Python that shares string objects between sessions, 1.5x–2.65x. In the ablation, compression (zstd + freeze) accounts for 72–82% of the saved physical bytes. Python copies are the weakest baseline, and much of that RSS gap is Python heap fragmentation; see the baselines above.
