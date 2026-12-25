# model-proofs/ — specification model of the store in AnTT (24/12/2026)

Before the Rattle compiler was built, the store's core idea was modelled directly in AnTT (Rattle's proof language): a table from logical block to physical id, and a heap from physical id to content.

- `contract/src/RamZip.antt`: 4 theorems.
  1. read-after-write for a fresh (copy-on-write) block;
  2. isolation: writing a fresh block leaves every other logical block unchanged, **if** the fresh id was not referenced by that other block;
  3. read-after-write for a deduplicated write (pointing at an existing block with the same content);
  4. isolation for a deduplicated write, with no extra hypothesis (the heap is not modified).
- `contract_neg/src/Bad.antt`: theorem 2 **without** the hypothesis "f is not referenced". AnTT rejects it and prints a counterexample (`results/antt_check_bad.txt`).
- `results/antt_check_good.txt`: 6 declarations admitted, 0 rejected.

This is a model, not the Rust code: it proves the design rules, not the implementation. The implementation-level proofs are in [`../rattle-port/`](../rattle-port/).

## Reproduce

Needs AnTT built from a Rattle checkout (`build_antt.sh`, with `RATTLE_TREE=/path/to/rattle`). The project files mount AnTT's standard library from `../../rattle/antt/lib`, so clone Rattle as `rattle/` at the repo root, or edit the mounts.

```sh
cd contract && ../../rattle/antt/target/release/antt check --no-cache src       # exit 0
cd ../contract_neg && ../../rattle/antt/target/release/antt check --no-cache src # exit 1, 1 rejected
```
