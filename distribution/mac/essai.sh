#!/bin/bash
# Claude Desktop accepte-t-il plusieurs comptes ouverts en même temps sur Mac ?
# À lancer sur une machine d'essai : le script ouvre et ferme Claude.
set -u
[ "${CI:-}" = true ] || { echo "Seulement sur une machine d'essai."; exit 1; }
sortie="$PWD/sortie"; mkdir -p "$sortie"; echecs=0
verifie() { if eval "$2"; then echo "OK     $1"; else echo "ECHEC  $1"; echecs=$((echecs + 1)); fi; }
photo() { screencapture -x "$sortie/$1.png" || echo "À savoir, capture $1 impossible"; }
# Sur Mac, Claude ne laisse pas de fichier SingletonLock : on lit la commande des programmes ouverts.
pids() {
  local fin="/MacOS/Claude"; [ "$1" = "$defaut" ] || fin="/MacOS/Claude --user-data-dir=$1"
  ps -axo pid=,command= | FIN="$fin" awk '{p=$1; sub(/^ *[0-9]+ +/, ""); f=ENVIRON["FIN"]; if (length($0) >= length(f) && substr($0, length($0)-length(f)+1) == f) print p}'
}
pid() { pids "$1" | head -1; }
ouvert() { [ -n "$(pid "$1")" ]; }
combien() { pids "$1" | grep -c .; }
devant() { osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier"; }
montre() { osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSRunningApplication.runningApplicationWithProcessIdentifier($1).activateWithOptions(3)"; }
attend() { for _ in $(seq 40); do eval "$1" && return 0; sleep 0.5; done; return 1; }
fenetres() { osascript -l JavaScript -e "ObjC.import('CoreGraphics'); ObjC.deepUnwrap(ObjC.castRefToObject(\$.CGWindowListCopyWindowInfo(1, 0))).filter(w => w.kCGWindowOwnerPID == ${1:-0} && w.kCGWindowLayer == 0 && w.kCGWindowBounds.Width > 200).length"; }

echo "--- installation"
sw_vers | tr '\n' ' '; uname -m
adresse="$(curl -fsS https://formulae.brew.sh/api/cask/claude.json | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d["url"], d["sha256"])')"
curl -fsSL -o claude.zip "${adresse% *}"
echo "${adresse#* }  claude.zip" | shasum -a 256 -c || exit 1
ditto -xk claude.zip /Applications
echo "Claude $(defaults read /Applications/Claude.app/Contents/Info CFBundleShortVersionString)"
verifie "un fichier pris avec curl n'est pas mis en quarantaine" '! xattr claude.zip | grep -q quarantine'

defaut="$HOME/Library/Application Support/Claude"
perso="$HOME/.config-claude-perso/Claude"; travail="$HOME/.config-claude-travail/Claude"
mkdir -p "$perso" "$travail"

echo "--- trois comptes"
open -n /Applications/Claude.app;                                         attend 'ouvert "$defaut"'
open -n /Applications/Claude.app --args --user-data-dir="$perso";   attend 'ouvert "$perso"'
open -n /Applications/Claude.app --args --user-data-dir="$travail"; attend 'ouvert "$travail"'
sleep 12
for c in defaut perso travail; do
  d="${!c}"; verifie "$c est ouvert (pid $(pid "$d"))" 'ouvert "$d"'
  echo "      fichiers : $(ls "$d" | wc -l | tr -d ' '), fenêtres : $(fenetres "$(pid "$d")" 2>&1)"
done
verifie "trois programmes différents" '[ "$(printf "%s\n" "$(pid "$defaut")" "$(pid "$perso")" "$(pid "$travail")" | sort -u | grep -c .)" = 3 ]'
verifie "chaque compte a ses propres données" '[ -e "$perso/Preferences" ] && [ -e "$travail/Preferences" ] && [ -e "$defaut/Preferences" ]'
ps -axo pid,command | grep "MacOS/Claude" | grep -v grep | cut -c1-150 | sed 's/^/      /'
photo 1-trois-comptes

echo "--- remettre un compte devant"
echo "      devant : $(devant), Perso : $(pid "$perso")"
montre "$(pid "$perso")"; sleep 2
verifie "Perso passe devant" '[ "$(devant)" = "$(pid "$perso")" ]'

echo "--- fermeture"
p="$(pid "$travail")"
verifie "Travail se ferme quand on le demande" '[ -n "$p" ] && kill -TERM "$p" && attend "! ouvert \"\$travail\""'
verifie "les deux autres restent ouverts" 'ouvert "$defaut" && ouvert "$perso"'
photo 2-apres-fermeture

echo "--- deuxième ouverture du même compte"
open -n /Applications/Claude.app --args --user-data-dir="$perso"
for t in 3 10 25; do sleep $((t == 3 ? 3 : t == 10 ? 7 : 15)); echo "      après $t s : $(combien "$perso") programme(s) pour Perso"; done
verifie "Claude refuse seul le doublon" '[ "$(combien "$perso")" = 1 ]'
photo 3-doublon

for d in "$defaut" "$perso"; do for p in $(pids "$d"); do kill -TERM "$p"; done; done
echo "$echecs échec(s)"; [ $echecs = 0 ]
