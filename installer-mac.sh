#!/bin/bash
# Installe ou met à jour Ruche sur Mac, sans mot de passe. Aucune fenêtre Claude ouverte n'est touchée.
#   curl -fsSL https://ruche.altplus.dev/mac.sh | bash
# Un fichier déjà téléchargé peut être donné : ./installer-mac.sh ruche-macos.dmg
main() {
  set -euo pipefail
  [ "$(uname)" = Darwin ] || { echo "Ce script est pour Mac."; exit 1; }
  [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 13 ] || { echo "Il faut macOS 13 ou plus récent."; exit 1; }
  local url="https://github.com/artsiders/ruche/releases/latest/download" work dmg to app
  work="$(mktemp -d)"
  trap 'hdiutil detach -quiet "'"$work"'/image" 2>/dev/null || true; rm -rf "'"$work"'"' EXIT
  dmg="${1:-}"
  if [ -z "$dmg" ]; then
    dmg="$work/ruche-macos.dmg"
    echo "Téléchargement de Ruche…"
    curl -fsSL -o "$dmg" "$url/ruche-macos.dmg"
    curl -fsSL -o "$work/SHA256SUMS" "$url/SHA256SUMS"
    (cd "$work" && grep ' ruche-macos.dmg$' SHA256SUMS | shasum -a 256 -c - >/dev/null) || { echo "Le fichier reçu est abîmé. Réessaie."; exit 1; }
  fi
  mkdir "$work/image"
  hdiutil attach -quiet -nobrowse -readonly -mountpoint "$work/image" "$dmg"

  to=/Applications; [ -w "$to" ] || { to="$HOME/Applications"; mkdir -p "$to"; }
  app="$to/Ruche.app"
  # Copie d'abord à côté : une copie interrompue ne laisse pas une app à moitié remplacée.
  rm -rf "$to/.Ruche-nouvelle.app"
  ditto "$work/image/Ruche.app" "$to/.Ruche-nouvelle.app"
  # Ferme la fenêtre de Ruche si elle est ouverte ; une sauvegarde en cours se termine.
  if [ -S "${TMPDIR:-/tmp}/ruche.sock" ]; then
    printf 'quit \n' | nc -U -w 1 "${TMPDIR:-/tmp}/ruche.sock" >/dev/null 2>&1 || true
    for _ in $(seq 50); do pgrep -qf "^$app/Contents/MacOS/ruche" || break; sleep 0.2; done
  fi
  rm -rf "$app"
  mv "$to/.Ruche-nouvelle.app" "$app"
  echo "Ruche est installée dans $to."
  [ -d /Applications/Claude.app ] || [ -d "$HOME/Applications/Claude.app" ] || echo "Il te faut aussi Claude Desktop : https://claude.ai/download"
  open "$app"
}
main "$@"
