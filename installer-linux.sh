#!/usr/bin/env bash
# Installe Ruche pour l'utilisateur courant, sans sudo. Aucune instance Claude ouverte n'est touchée.
# Si l'ancien Claude Hub est présent, ses instances sont reprises et ses raccourcis gardent leur place au dock.
#   ./installer-linux.sh            installer ou mettre à jour
#   ./installer-linux.sh --retour   remettre l'ancien Claude Hub
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
bin="$HOME/.local/bin"
apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor/scalable/apps"
autostart="$HOME/.config/autostart"
conf="$HOME/.config/ruche"
old="$HOME/apps/claude-launcher"          # ancien Claude Hub
saved="$HOME/.local/share/ruche/avant"    # ses fichiers, tels qu'ils étaient
lock="${XDG_RUNTIME_DIR:-/tmp}/claude-hub-tray.lock"

stop_ui() {  # seulement Ruche et l'ancienne interface, jamais Claude ni une sauvegarde en cours
  pkill -u "$UID" -f "^python3 $old/hub_(gui|tray)\.py" || true
  pkill -u "$UID" -f "^([^ ]*/)?ruche( --new)?$" || true
  pkill -u "$UID" -x ruche-tray || true
  for _ in $(seq 20); do flock -n "$lock" true && return; sleep 0.1; done
}
start_tray() {  # dans son propre groupe, indépendant du terminal qui installe
  if command -v systemd-run >/dev/null; then
    setsid systemd-run --user --scope --quiet "$@" </dev/null >/dev/null 2>&1 &
  else
    setsid "$@" </dev/null >/dev/null 2>&1 &
  fi
}

if [ "${1:-}" = "--retour" ]; then
  [ -d "$saved" ] || { echo "Aucun ancien Claude Hub à remettre."; exit 1; }
  stop_ui
  systemctl --user disable --now ruche-backup.timer >/dev/null 2>&1 || true
  rm -f "$autostart/ruche-tray.desktop"
  cp -p "$saved"/applications/*.desktop "$apps/"
  cp -p "$saved"/icons/*.svg "$icons/" 2>/dev/null || true
  [ -f "$saved/claude-hub-tray.desktop" ] && cp -p "$saved/claude-hub-tray.desktop" "$autostart/"
  [ -f "$old/claude-hub.avant-ruche" ] && cp -p "$old/claude-hub.avant-ruche" "$old/claude-hub"
  [ -f "$saved/minuterie-active" ] && systemctl --user enable --now claude-hub-backup.timer
  start_tray "$bin/claude-hub" tray
  echo "Ancien Claude Hub remis en place. Tes instances et toutes les sauvegardes sont conservées."
  exit
fi

# Archive téléchargée : les programmes sont à côté. Code source : ils sont dans target/release.
from="$here"; icon="$here/ruche.svg"
if [ -f "$here/Cargo.toml" ]; then from="$here/target/release"; icon="$here/crates/app/ui/icons/app.svg"; fi
for f in ruche ruche-tray; do
  [ -x "$from/$f" ] || { echo "Il manque $from/$f. Avec le code source, compile d'abord : cargo build --release"; exit 1; }
done
"$from/ruche" --help >/dev/null || { echo "Ce Linux est trop ancien, ou n'est pas en 64 bits (x86_64)."; exit 1; }
mkdir -p "$bin" "$icons" "$conf"

first=0; [ -f "$conf/settings.json" ] || first=1
from_hub=0; [ -f "$old/profiles.conf" ] && [ ! -L "$old/profiles.conf" ] && from_hub=1

if [ $from_hub = 1 ] && [ ! -d "$saved" ]; then
  mkdir -p "$saved.part"/{applications,icons}
  cp -p "$apps"/claude-hub*.desktop "$saved.part/applications/" 2>/dev/null || true
  [ -f "$apps/claude-hub.desktop.avant-ruche" ] && cp -p "$apps/claude-hub.desktop.avant-ruche" "$saved.part/applications/claude-hub.desktop"
  cp -p "$icons"/claude-hub*.svg "$saved.part/icons/" 2>/dev/null || true
  cp -p "$autostart/claude-hub-tray.desktop" "$saved.part/" 2>/dev/null || true
  systemctl --user is-enabled --quiet claude-hub-backup.timer 2>/dev/null && touch "$saved.part/minuterie-active"
  mv "$saved.part" "$saved"
fi

stop_ui
install -m755 "$from"/{ruche,ruche-tray} "$bin/"
cp "$icon" "$icons/ruche.svg"
"$bin/ruche" install

if [ $from_hub = 1 ]; then
  # Une seule liste d'instances : l'ancienne commande lit désormais celle de Ruche.
  cp -p "$old/profiles.conf" "$saved/profiles.conf"
  ln -sfn "$conf/profiles.conf" "$old/profiles.conf"
fi
if [ $first = 1 ]; then
  hours=0; [ -f "$saved/minuterie-active" ] && hours=3
  "$bin/ruche" settings tray=on backup=$hours
else
  "$bin/ruche" settings   # réapplique les réglages enregistrés
fi
pkill -u "$UID" -x ruche-tray || true   # relancée plus bas, dans son propre groupe
sleep 0.3
# Retirés une fois leurs remplaçants en place.
systemctl --user disable --now claude-hub-backup.timer >/dev/null 2>&1 || true
rm -f "$autostart/claude-hub-tray.desktop"
if grep -q '"tray": true' "$conf/settings.json"; then start_tray "$bin/ruche-tray"; fi
echo "Ruche est installée : ouvre-la depuis le menu des applications."
command -v claude-desktop >/dev/null || [ -x /usr/bin/claude-desktop ] || echo "Claude Desktop n'a pas été trouvé : installe-le pour ouvrir tes comptes."
[ -d "$saved" ] && echo "Pour remettre l'ancien Claude Hub : $here/installer-linux.sh --retour" || true
