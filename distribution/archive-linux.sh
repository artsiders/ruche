#!/usr/bin/env bash
# Compile Ruche et fabrique les fichiers à distribuer : .deb, .rpm et archive.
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

cargo build --locked --release

work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
mkdir "$work/$name"
cp target/release/{ruche,ruche-tray} installer-linux.sh LICENSE "$work/$name/"
cp crates/app/ui/icons/app.svg "$work/$name/ruche.svg"
cp distribution/LISEZMOI.txt "$work/$name/"
python3 distribution/licences.py > "$work/$name/LICENCES-TIERCES.txt"
tar -C "$work" --owner=0 --group=0 -czf "$out/ruche-linux-x86_64.tar.gz" "$name"

# Même contenu dans les deux paquets.
root="$work/racine"
install -Dm755 -t "$root/usr/bin" target/release/{ruche,ruche-tray}
install -Dm644 -t "$root/usr/share/applications" distribution/ruche.desktop
install -Dm644 crates/app/ui/icons/app.svg "$root/usr/share/icons/hicolor/scalable/apps/ruche.svg"
install -Dm644 LICENSE "$root/usr/share/doc/ruche/copyright"
install -Dm644 -t "$root/usr/share/doc/ruche" "$work/$name/LICENCES-TIERCES.txt"

rpmbuild -bb --quiet --target x86_64 --define "_topdir $work/rpm" --define "racine $root" \
  --define "numero $version" distribution/ruche.spec
cp "$work"/rpm/RPMS/x86_64/*.rpm "$out/ruche-linux-x86_64.rpm"

mkdir "$root/DEBIAN"
sed "s/@VERSION@/$version/; s/@TAILLE@/$(du -sk "$root/usr" | cut -f1)/" distribution/deb-control > "$root/DEBIAN/control"
chmod -R u=rwX,go=rX "$root"
dpkg-deb --root-owner-group -Zxz --build "$root" "$out/ruche-linux-x86_64.deb"

cd "$out" && sha256sum ruche-linux-x86_64.{deb,rpm,tar.gz} > SHA256SUMS
