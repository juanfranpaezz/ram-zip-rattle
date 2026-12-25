# ctxarena — arena de contextos de agentes en RAM (24/12/2026)

Benchmarks sinteticos. La medicion con trayectorias reales de agentes esta en [../real-trajectories/](../real-trajectories/).
Los datos sinteticos salen de `../data/corpus.txt` (ver `../prototype/scripts/make_corpus.sh`), o de la ruta en `CORPUS`.

Guarda los contextos de muchos agentes comprimidos y deduplicados: bloques cortados por contenido (CDC ~4 KiB),
dedup blake3 en un pool compartido, zstd/lz4 por bloque, copy-on-write, prefijos compartidos (system prompt + tools),
fork barato, freeze de sesiones quietas. Camino caliente determinista: sin LLM, sin red.

## Instalar
    # compilar el wheel: pip install maturin && CARGO_BUILD_JOBS=2 maturin build --release && pip install target/wheels/*.whl
    # (el wheel precompilado no esta en este repo)
    # Rust: ctxarena = { path = "ctxarena" }

## API (Python; la de Rust es igual, con Result)
    a = ctxarena.Arena(block_size=4096, cdc=True, codec="zstd1", dedup=True, cache_mb=0)   # o Arena(**plan["best"])
    p = a.register_prefix(system_prompt + tools)        # se guarda UNA vez
    s = a.create_session(prefix=p)
    a.append(s, b"...")  /  a.append_message(s, "tool", {"items": [...]}, toon=True)   # dict -> JSON o TOON
    a.read_context(s) -> bytes ; a.read_text(s) -> str ; a.read_range(s, off, n)
    a.edit(s, off, b"...")   # mismo largo, CoW por bloque ;  a.truncate(s, n)
    f = a.fork(s)            # rama: comparte todos los bloques
    a.drop_session(s) ; a.freeze(s) ; a.freeze_idle(idle_ops) ; a.compact()
    a.stats() -> dict (logical/physical bytes, bloques, hits, dedup) ; a.check()  # invariantes
    ctxarena.plan(samples, prefix=None, slo_p99_us=1000) -> {"best": kwargs, "candidates": [...]}   # fuera de linea
    ctxarena.to_toon(obj) -> str

## Reproducir
    cargo test --release -j2                 # fuzz vs modelo (FUZZ_SEEDS=200 -> 3,6 M ops)
    scripts/mutants.sh                       # 4 bugs plantados + control -> results/mutants/
    python tests/test_py.py 5000             # fuzz de los bindings (100k ops)
    python tests/toon_gen.py /tmp/t.jsonl 1 3000 && node tests/toon_roundtrip.mjs /tmp/t.jsonl
    scripts/bench.sh                         # Rust, 1500 sesiones x 30k turnos -> results/bench.jsonl
    scripts/demo.sh                          # orquestador Python 500 agentes -> results/demo.jsonl

## Numeros medidos (box de 16 GB, 8 vCPU; RSS = VmRSS despues - antes, un proceso por modo)
Bench Rust, 1500 sesiones, 30k turnos, 3 semillas (media):
| modo | RSS MiB | lectura contexto media / p99 |
|---|---|---|
| Vec<u8> sin comprimir (JSON) | 227,2 | 5,6 / 9,2 us |
| arena (solo CDC+dedup) | 91,1 | 186 / 669 us (p99 430-1145) |
| + prefijo registrado | 82,9 | 164 / 397 us |
| + freeze de sesiones quietas | 54,9 (4,1x) | 168 / 408 us |
| idem con lz4 | 72,3 (3,1x) | 58 / 139 us |
| TOON: sin comprimir -> prefijo+freeze | 166,5 -> 49,4 | 3,4/6,3 -> 158/372 us |

Demo Python (500 agentes, 20k turnos, 425 forks, 182 bajas, contexto medio 883 KiB, semilla 2026):
| modo | RSS MiB | lectura media / p99 |
|---|---|---|
| Python, listas de str con objetos compartidos | 172,0 | 0,40 / 3,5 ms |
| Python, copia por sesion (como al cargar de JSON/DB) | 554,8 | 0,42 / 4,5 ms |
| ctxarena zstd1 | 96,5 (estimado propio 29,3) | 1,96 / 18,6 ms |
| ctxarena lz4 | 107,5 | 1,34 / 14,2 ms |
| idem con MALLOC_MMAP_THRESHOLD_=131072: Python compartido / copias / arena | 124,5 / 507,3 / 47,0 | arena 3,0 ms media |
Semilla 11: 188,0 / 724,4 / 127,4 MiB.

Correctitud: fuzz Rust 3,6 M ops (645.834 lecturas comparadas, 37.200 chequeos de refcount, al final 0 bloques = sin fugas);
mutacion: 4/4 bugs plantados hacen fallar el fuzz y el codigo sin mutar pasa (`scripts/mutants.sh`, logs en `results/mutants/`; el claim original no tenia script y se reemplazo por este); fuzz con 200 semillas en `results/fuzz_200seeds.log`; fuzz Python 100k ops; 6 corridas del bench y 2 del demo comparadas byte a byte contra copia sin comprimir: todas iguales.
TOON: 15.000 objetos aleatorios vuelven identicos con el decoder de referencia salvo 2, que fallan igual con el encoder de referencia;
con la ultima version la salida es identica byte a byte a la de referencia en 5000/5000.

## Limites honestos
- Leer el contexto entero cuesta descomprimirlo: ~30x mas lento que memcpy en Rust y ~5x en Python. Sobra frente a una llamada a un LLM (segundos), no sirve para datos que se leen millones de veces por segundo.
- Contra Python bien escrito (objetos compartidos) la ganancia es 1,8x de RSS; contra copias por sesion, 5,7x.
- El RSS depende del allocator: el estimado interno (29 MiB) y el RSS (96 MiB) difieren por buffers temporales de lectura que glibc retiene.
- edit() es de mismo largo; para reemplazar un mensaje usar truncate()+append(). No es thread-safe (un Arena por hilo o un lock).
- El planificador eligio zstd3 en la muestra; en el demo da la misma RAM que el default (96,8 vs 96,5 MiB): aca no aporta.
- Esta biblioteca no esta verificada. En ../rattle-port/ hay un modelo aparte, verificado en Rattle, del refcount y el copy-on-write con bloques u64.
- La dedup confia en blake3 truncado a 128 bits mas el largo del bloque; ante un hash igual no compara bytes.
- Linea base: con trayectorias reales, zstd1 sobre cada sesion entera, sin dedup, guarda menos bytes (56,7 vs 95,7 MiB en nebius_full) y lee mas rapido (16,8 vs 52,3 us). Ver ../real-trajectories/results/baselines_summary.md.
