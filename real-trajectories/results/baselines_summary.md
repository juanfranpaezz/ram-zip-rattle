# Baselines vs ctxarena on real agent trajectories (25/12/2026)

Raw data: `baselines.jsonl` (one line per run). Script: `../baselines.py`, run by `../run_baselines.sh` with `RELOCATE=1`.
Machine: 8 vCPU, 16 GiB. One process per run. All runs of a dataset give the same blake3 digest of every read and of every final context (column `reads_digest` / `final_digest`), so every mode returns byte-identical contexts.

Columns: stored = ctxarena `stats().physical_bytes`, or for the baselines the `sys.getsizeof` sum of what is kept (shared objects counted once, plus the dictionary when used). RSS as is = VmRSS at the end minus at the start. RSS relocated = the baseline state pickled, freed and reloaded in the same process (not applicable to ctxarena, whose storage is off the Python heap). Hot read = full-context read before each assistant turn while sessions run; cold read = reading each context once at the end. Latencies are indicative (single run, load recorded per line).

Modes: py_copies (Python list of str per session); arena (ctxarena zstd1 + freeze); zmsg1 / zmsg1_dict / zmsg3_dict (one zstd frame per message, with or without a 112 KiB dictionary trained on the first 3,000 messages, slightly optimistic); gzip_msg (zlib 6 per message); zsess1 / zsess3 (active session in clear plus 64 KiB zstd frames, recompressed as one frame when the session ends); pickle_zstd (active session in clear, pickled and zstd1-compressed when it ends).

### nebius_full (6670 sessions, 370.9 MiB logical)

| mode | stored MiB | RSS as-is MiB | RSS relocated MiB | hot read mean / p99 µs | cold read mean µs | elapsed s | load start |
|---|---|---|---|---|---|---|---|
| py_copies | 397.2 | 439.3 | 450.5 | 5.4 / 31.7 | 15 | 7.8 | 3.38 |
| arena | 95.7 | 136.9 | n/a | 52.3 / 182.8 | 71.9 | 17.8 | 3.02 |
| zmsg1 | 160.2 | 387.5 | 213.3 | 195.6 / 1044 | 160.6 | 45 | 2.57 |
| zmsg1_dict | 130.6 | 376.6 | 176.4 | 123.1 / 483.1 | 107.1 | 30.9 | 2.81 |
| zmsg3_dict | 117.7 | 376.9 | 166.9 | 116.9 / 452.9 | 102.1 | 30.1 | 2.51 |
| gzip_msg | 151.4 | 180.5 | 204.3 | 354.7 / 1339.2 | 379.5 | 82.2 | 2.14 |
| zsess1 | 56.7 | 371.0 | 84.5 | 16.8 / 97.7 | 30.9 | 10.2 | 1.50 |
| zsess3 | 54.2 | 371.2 | 82.6 | 16.5 / 96.1 | 30.7 | 10.4 | 1.43 |
| pickle_zstd | 57.6 | 373.6 | 86.9 | 7.3 / 40.1 | 51.9 | 8.3 | 1.43 |

### nebius_single (1213 sessions, 74.7 MiB logical)

| mode | stored MiB | RSS as-is MiB | RSS relocated MiB | hot read mean / p99 µs | cold read mean µs | elapsed s | load start |
|---|---|---|---|---|---|---|---|
| py_copies | 80.5 | 89.8 | 91.4 | 5.4 / 26.5 | 17.9 | 1.6 | 1.37 |
| arena | 19.4 | 30.9 | n/a | 56.6 / 205.8 | 81.7 | 3.9 | 1.37 |
| zmsg1 | 34.6 | 84.8 | 45.8 | 212.8 / 950.6 | 182.4 | 10 | 1.34 |
| zmsg1_dict | 27.9 | 74.0 | 29.3 | 127.6 / 372.9 | 121.8 | 6.7 | 1.29 |
| zmsg3_dict | 24.0 | 74.3 | 25.5 | 118.3 / 345.2 | 120.2 | 6.5 | 1.26 |
| gzip_msg | 32.8 | 40.0 | 44.3 | 383.8 / 1258.8 | 416.2 | 18.4 | 1.22 |
| zsess1 | 10.8 | 79.0 | 19.8 | 19 / 112.7 | 37.1 | 2.3 | 1.17 |
| zsess3 | 10.4 | 79.8 | 20.1 | 18.6 / 105.7 | 35 | 2.3 | 1.16 |
| pickle_zstd | 11.0 | 80.8 | 21.1 | 8 / 43.1 | 61.7 | 1.8 | 1.16 |

### swegym_full (2019 sessions, 100.6 MiB logical)

| mode | stored MiB | RSS as-is MiB | RSS relocated MiB | hot read mean / p99 µs | cold read mean µs | elapsed s | load start |
|---|---|---|---|---|---|---|---|
| py_copies | 105.9 | 114.3 | 116.4 | 5.5 / 39.7 | 15.8 | 1.6 | 1.14 |
| arena | 24.7 | 37.4 | n/a | 72.9 / 342.8 | 72.9 | 4.2 | 1.14 |
| zmsg1 | 35.5 | 101.6 | 46.0 | 132.4 / 529.7 | 121.2 | 6.4 | 1.13 |
| zmsg1_dict | 29.5 | 90.6 | 29.1 | 104.7 / 445.8 | 88.2 | 5.4 | 1.12 |
| zmsg3_dict | 27.1 | 91.3 | 27.6 | 109.6 / 477.4 | 91.7 | 5.8 | 1.19 |
| gzip_msg | 33.7 | 40.1 | 44.4 | 300.2 / 1230.1 | 288.4 | 14 | 1.18 |
| zsess1 | 20.6 | 100.7 | 27.9 | 34.2 / 251.5 | 40.1 | 2.9 | 1.14 |
| zsess3 | 19.7 | 103.9 | 28.6 | 34.1 / 246.4 | 39.4 | 3.1 | 1.13 |
| pickle_zstd | 20.8 | 101.5 | 28.5 | 9.5 / 79.5 | 78.9 | 2.1 | 1.13 |

### swegym_single (373 sessions, 10.7 MiB logical)

| mode | stored MiB | RSS as-is MiB | RSS relocated MiB | hot read mean / p99 µs | cold read mean µs | elapsed s | load start |
|---|---|---|---|---|---|---|---|
| py_copies | 11.5 | 13.2 | 14.3 | 3.4 / 22.7 | 7.8 | 0.2 | 1.12 |
| arena | 3.0 | 7.0 | n/a | 42.4 / 166.8 | 41.3 | 0.4 | 1.12 |
| zmsg1 | 4.1 | 12.0 | 7.5 | 109.8 / 422.5 | 107.5 | 0.8 | 1.12 |
| zmsg1_dict | 3.2 | 0.8 | -4.8 | 60.6 / 225 | 53.6 | 0.6 | 1.12 |
| zmsg3_dict | 2.9 | 1.4 | -4.2 | 63.4 / 225.9 | 52.2 | 0.7 | 1.12 |
| gzip_msg | 3.9 | 5.7 | 6.7 | 215.5 / 824 | 174.6 | 1.5 | 1.12 |
| zsess1 | 2.3 | 13.2 | 6.0 | 15.2 / 128.1 | 25.8 | 0.2 | 1.19 |
| zsess3 | 2.2 | 13.9 | 6.5 | 15.7 / 135.1 | 32.2 | 0.3 | 1.19 |
| pickle_zstd | 2.3 | 12.9 | 6.0 | 6.2 / 58.4 | 39.5 | 0.2 | 1.19 |

Note: in `swegym_single` the dictionary modes show RSS deltas near or below zero, because the RSS baseline is taken after training the dictionary and the trainer's memory is released later. Those two cells are not meaningful.

Dedup contribution (from `real.jsonl`, `nebius_full`, physical bytes): without compression, adding dedup goes from 388,065,401 to 362,776,749 bytes (6.5% less); with per-block zstd1 and no prefix or fork sharing, from 178,313,209 to 160,957,996 (9.7% less).
