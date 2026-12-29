#!/usr/bin/env bash
# Teste, compile et range Ruche dans une archive prête à distribuer.
# À lancer sur le plus ancien Linux visé : le programme demande au moins la glibc de cette machine.
#   distribution/archive-linux.sh DOSSIER_DE_SORTIE
set -euo pipefail
out="$(mkdir -p "$1" && cd "$1" && pwd)"
cd "$(dirname "$0")/.."
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
name="ruche-$version-linux-x86_64"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
# Aucun chemin de la machine de compilation dans les programmes.
export RUSTFLAGS="--remap-path-prefix=$PWD=/ruche --remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$HOME=/home"

cargo test --locked --workspace
cargo build --locked --release

work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
mkdir "$work/$name"
cp target/release/{ruche,ruche-tray} installer-linux.sh LICENSE "$work/$name/"
cp crates/app/ui/icons/app.svg "$work/$name/ruche.svg"
cp distribution/LISEZMOI.txt "$work/$name/"
python3 distribution/licences.py > "$work/$name/LICENCES-TIERCES.txt"
tar -C "$work" --owner=0 --group=0 -czf "$out/ruche-linux-x86_64.tar.gz" "$name"
cd "$out" && sha256sum ruche-linux-x86_64.tar.gz > ruche-linux-x86_64.tar.gz.sha256
