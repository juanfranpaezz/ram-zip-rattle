# Resumen (medias de 3 repeticiones; RSS = VmRSS al final - al inicio; carga 4,4-7,8 en 8 vCPU por el build de Rattle)

| dataset | sesiones | ctx medio leído KiB | Py copias MiB | Py compartido | Rust sin comprimir | arena zstd1 (Py) | arena zstd1+freeze (Py) | arena lz4+freeze (Py) | ganancia vs copias | vs compartido |
|---|---|---|---|---|---|---|---|---|---|---|
| nebius_full | 6670 | 43.8 | 434.7 | 377.8 | 437.4 | 193.6 | 142.4 | 174.1 | 3.05x | 2.65x |
| nebius_single | 1213 | 46.4 | 89.4 | 83.7 | 91.5 | 43.4 | 34.8 | 39.7 | 2.57x | 2.41x |
| swegym_full | 2019 | 52.9 | 114.0 | 100.2 | 122.2 | 52.0 | 42.5 | 49.8 | 2.68x | 2.36x |
| swegym_single | 373 | 33.3 | 13.2 | 11.6 | 15.8 | 8.7 | 7.7 | 7.8 | 1.71x | 1.51x |

## Descomposición de la ganancia (bytes físicos estimados, Rust, una técnica más por paso)

| dataset | nada | +prefijo | +fork | +dedup | +zstd1 | +freeze | % por compresión (zstd+freeze) |
|---|---|---|---|---|---|---|---|
| nebius_full | 402.0 | 398.1 | 370.1 | 346.0 | 149.2 | 95.7 | 82% |
| nebius_single | 80.5 | 74.9 | 74.9 | 69.5 | 28.8 | 19.4 | 82% |
| swegym_full | 110.3 | 109.5 | 98.8 | 86.5 | 36.2 | 24.7 | 72% |
| swegym_single | 12.1 | 10.2 | 10.2 | 10.1 | 4.8 | 3.0 | 79% |

Correctitud: en las 200 corridas, el hash blake3 de todas las lecturas y de los contextos finales es idéntico dentro de cada dataset (1 valor por dataset); invariantes OK en todas.
