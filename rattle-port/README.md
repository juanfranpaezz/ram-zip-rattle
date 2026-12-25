# Modelo verificado de refcount y copy-on-write en Rattle (25/12/2026)

Modelo del núcleo de refcount y copy-on-write del almacén ([`../prototype/`](../prototype/)) en Rattle, con contratos `requires`/`ensures` que el compilador prueba. Es un modelo aparte con bloques u64, no ctxarena: nada de ctxarena está verificado.
Es trabajo de portfolio, no un producto.

## Qué hay
- `store/`: el crate `blockstore`. `src/lib.rt` tiene el código y los contratos, `specs/Lib.antt` el vocabulario y `proofs/` las pruebas (5 archivos).
- `bench/`: programa de correctitud y benchmark en Rattle (O3).
- `rust-ref/`: el mismo algoritmo, línea por línea, en Rust, con el mismo programa de bench.
- `scripts/`: `negative.sh` (pruebas negativas), `bench.sh` y `peak.py` (mide RAM leyendo /proc).
- `results/`: salidas crudas (`bench.txt`, `negative/`, `proof_measure_*.err`).
- El repo de Rattle (commit 3237c149) **no** está incluido. Ver "Get the Rattle compiler" abajo.

## El modelo
- `slots[i]` vale 0 si el bloque lógico i está vacío, o p+1 si apunta al físico p.
- `phys[p]` guarda el contenido. Un bloque es un u64.
- `refs[p]` es el refcount de p.
- Escribir busca un físico vivo con el mismo contenido (dedup). Si no hay, reusa uno con refcount 0, y si tampoco hay, agrega uno al final.
- Nunca se pisa un físico con referencias. Eso es copy-on-write.

## Qué quedó probado (el build falla si algo no cierra)
Invariante de tipo de `Store`. Vale para todo valor y en cada borde público:
- `counted`: refs[p] = cantidad de i con slots[i] = p+1. **El refcount es exactamente el número de referencias**, así que no hay fugas ni doble free.
- `in_range`: todo puntero apunta a un físico que existe.
- `same_len`: hay un refcount por cada físico.
- `small`: hay menos de 2^32 lógicos.

Contratos, todos `#[total]` (terminan y no hacen panic), con `view s j` = el valor del lógico j:
1. `write(i, v)`: `view new i ≡ v`, y como `read` asegura `result ≡ view now i`, **leer lo escrito devuelve eso mismo**.
2. `write(i, v)`: para todo j ≢ i, `view new j ≡ view old j`, así que **escribir no cambia ningún otro bloque**. Lo mismo vale para `free`.
3. `free_all`: todo lógico queda en 0 y `live refs ≡ 0`, o sea que **liberar todo deja 0 bloques vivos**.

También quedaron probados `new`, `len`, `physical`, `read` y `live`. `live` cuenta los físicos vivos y el loop se probó contra la especificación. Las funciones internas `find`, `find_free`, `take_ref`, `drop_ref`, `alloc` y `relink` tienen contratos propios. Además hay 24 lemas puros sobre listas en `proofs/Counts.antt` (conteo, set, append).

Salió con 4 invariantes de loop, 9 respuestas a mano y el resto con la táctica por defecto (`with_elements` más mis lemas). Son 643 líneas entre código, specs y pruebas.

## Pruebas negativas (`scripts/negative.sh`)
El código sin cambios pasa como control (exit 0). Los 6 bugs plantados dan exit 1. Logs y diffs en `results/negative/`, resumen en `results/negative/summary.txt`.

| Bug plantado | Lo que rechaza |
|---|---|
| `take_ref` suma 2 | `take_ref` returns: `refs.new ≡ bump refs.old m` |
| `find_free` busca refs ≠ 0 (pisa un bloque compartido) | `find_free` found: `get_or refs result 0 ≡ 0` |
| `read` sin `requires i < len` | `at-m-requires`: índice fuera de rango |
| `write` también vacía el slot i+1 (`neg_others`) | propiedad de alto nivel de `write`: `returns-clause-others` |
| `relink` resta la ref del bloque nuevo en vez del viejo (fuga, `neg_leak_v2`), sin tocar las pruebas | la prueba a mano del invariante de refcount ya no tipa |
| `alloc` escribe en el físico 0 en vez del libre (`neg_cow_v2`) | la prueba a mano de `alloc` (copy-on-write) ya no tipa |

`neg_refcount` y `neg_cow` los atrapan los contratos locales de `take_ref` y `find_free`, que repiten el código, no el invariante global.

Diagnóstico `ctl_no_relink_proof`: el código **correcto** sin las pruebas a mano de `relink` también falla, con el mismo goal `invariant_of-self`. Por eso la prueba de fuga anterior, que sacaba esas pruebas, no demostraba nada, y se reemplazó por `neg_leak_v2`.

Ojo: el prover dice "no lo pude probar", no "es falso". Así funciona cualquier verificador.

## Números medidos (8 vCPU, 16 GiB, con nice 10 y otros procesos en la máquina)
Chequeo de pruebas del crate, 3 corridas después de tocar `src/lib.rt`:
- Build total: 2,7 a 3,0 s.
- `theorem`: 2,35 a 2,41 s, con pico de 714 a 716 MiB.
- `contracts`: 0,69 a 0,75 s, con pico de 421 a 424 MiB.
- La primera vez Bazel chequea la lógica y la std: 334 s con 4 jobs (`results/bazel_hello.log`). El pico de RAM de ese paso no lo medí.

Correctitud: ops al azar (60% write, 10% free, 30% read) contra un `Vec<u64>` de referencia. Después se releen los N bloques y se compara.
- 2.000.000 ops (N=4096 y N=1.048.576) y 1.000.000 ops (N=65.536). Cero diferencias.
- `live` = valores distintos vivos en todas las corridas, y `live` después de `free_all` = 0.
- Rattle y Rust dan el mismo checksum en las 3 configuraciones.

Bench con la misma semilla y las mismas ops. Mediana de 3 corridas, en ns/op:

| N lógicos | K distintos | ops | write Rattle | write Rust | read Rattle | read Rust | pico RSS Rattle | pico RSS Rust |
|---|---|---|---|---|---|---|---|---|
| 4.096 | 256 | 2M | 125 | 100 | 3 | 3 | 396 KiB | 2.340 KiB |
| 65.536 | 4.096 | 1M | 1.717 | 1.407 | 3 | 3 | 2.424 KiB | 4.040 KiB |
| 1.048.576 | 64 | 2M | 58 | 60 | 7 | 7 | 27.688 KiB | 28.748 KiB |

- El RSS al arrancar es de 212 a 216 KiB en Rattle y de 1.948 a 2.144 KiB en Rust. La diferencia de pico es sobre todo el runtime, no el almacén.
- write va de 0,97x a 1,25x el tiempo de Rust, y read empata. Es el mismo algoritmo ingenuo en los dos lenguajes: solo dice que el compilador de Rattle no agrega costo apreciable acá, no es un resultado de rendimiento.

## Qué NO está probado ni resuelto (honesto)
- **El bloque es un u64.** Con 8 bytes, la dedup no ahorra RAM: cada lógico ya ocupa 8 B de puntero. Lo probado es la lógica de punteros y refcounts, que no depende del tamaño. Pasar a bloques de bytes de 4 KiB pide pruebas sobre `Vec<u8>` que no hice.
- **La búsqueda de dedup es lineal:** O(físicos), y por eso write tarda 1,7 µs con 4096 valores. El Rust de [`../prototype/`](../prototype/) usa hash blake3. Un índice hash verificado queda pendiente.
- **No hay compresión.** No usé la zlib verificada: con bloques u64 no tiene sentido, y conectarla pide bloques de bytes.
- **"No hay dos físicos vivos con el mismo contenido" no está probado.** Sí está medido: `live = distintos` en todas las corridas.
- **El programa de bench se compila con `proved = False`.** Es código de medición. La biblioteca se prueba aparte, desde el mismo fuente.
- **Base de confianza de Rattle.** El front end (fuente a MIR) se confía, y el binario `rattle` no está verificado, porque linkea AnTT y musl. El bootstrap no se verifica, y no corrí el recheck con AnTT solo. Un programa verificado puede abortar si se queda sin stack o sin heap, y `push` puede abortar.

## Problemas que aparecieron
- No había `bazel`, así que bajé bazelisk de GitHub releases ($0).
- `build/rattle` no existía mientras corría la etapa 5. Copié el árbol a `tree/` y le puse el binario de la etapa 4.
- En AnTT, `data` es palabra reservada: el campo pasó a llamarse `phys`.
- `eqb (suc k) 0` no computa con nats nativos. Lo resolví con `grind`.
- El invariante de `Store` no se puede nombrar desde `proofs/`, así que lo armé campo por campo.
- La prueba negativa de la fuga fallaba al principio por nombres y no por el invariante. Le saqué las respuestas a mano, pero una auditoría mostró que así tampoco servía (el código correcto sin esas respuestas falla igual). Se reemplazó por `neg_leak_v2` y se agregó el control.

## Get the Rattle compiler

```sh
git clone https://github.com/anthropics/rattle "$RATTLE_TREE"
git -C "$RATTLE_TREE" checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
(cd "$RATTLE_TREE/antt" && rustup target add x86_64-unknown-linux-musl)
(cd "$RATTLE_TREE/rattle" && ./bootstrap.sh)        # deja rattle/build/rattle
```

Hace falta x86-64 Linux, rustup, gcc y Bazelisk instalado como `bazel`.

## Building Rattle

El compilador se compiló desde el código fuente en el commit `3237c1496bb7566637d2bacf51c67d8c984d4e56`, con los comandos de arriba. Las etapas 4 y 5 del bootstrap dieron el mismo binario: `build/rattle` sha256 `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0`.

`sync.sh` copia `store/` y `bench/` a `$RATTLE_TREE/rattle/ramzip/` y corre bazel con nice 10. Si `RATTLE_TREE` no está definido, usa `./tree`.

## Reproducir

```sh
cd rattle-port
export RATTLE_TREE=/path/to/rattle
./sync.sh build //ramzip/store:blockstore   # prueba todo; la primera vez chequea lógica + std (~6 min)
./sync.sh build //ramzip/bench:bench        # binario O3
(cd rust-ref && cargo build --release)
./scripts/bench.sh
./scripts/negative.sh
python3 scripts/peak.py blockstore -- ./sync.sh build //ramzip/store:blockstore
```
