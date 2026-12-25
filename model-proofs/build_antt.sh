#!/bin/bash
# Instala rustup aislado (sin tocar PATH global) y compila AnTT
set -x
# Usa el rustup del sistema, o define RUSTUP_HOME/CARGO_HOME para uno aislado.
if ! command -v rustup >/dev/null && [ ! -x "${CARGO_HOME:-$HOME/.cargo}/bin/rustup" ]; then
  curl -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path --default-toolchain none --profile minimal
fi
export PATH=${CARGO_HOME:-$HOME/.cargo}/bin:$PATH
cd "${RATTLE_TREE:-$(dirname "$0")/../rattle}/antt"   # RATTLE_TREE: raiz del repo de Rattle
cargo build --release -p antt -p antt-core
echo EXIT=$?
