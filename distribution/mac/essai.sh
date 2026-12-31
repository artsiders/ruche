#!/bin/bash
# Essaie Ruche avec le vrai Claude Desktop, sur un Mac neuf et sans compte.
#   distribution/mac/essai.sh ruche-macos.dmg
set -u
[ "${CI:-}" = true ] || { echo "Seulement sur une machine d'essai : le script ouvre et ferme Claude."; exit 1; }
dmg="$PWD/$1"; sortie="$PWD/sortie"; mkdir -p "$sortie"; echecs=0
app=/Applications/Ruche.app; ruche="$app/Contents/MacOS/ruche"
agent="$HOME/Library/LaunchAgents/dev.altplus.ruche.sauvegarde.plist"; service="gui/$(id -u)/dev.altplus.ruche.sauvegarde"
verifie() { if eval "$2"; then echo "OK     $1"; else echo "ECHEC  $1"; echecs=$((echecs + 1)); fi; }
photo() { screencapture -x "$sortie/$1.png" || echo "À savoir, capture $1 impossible"; }
attend() { for _ in $(seq $(($1 * 2))); do eval "$2" && return 0; sleep 0.5; done; return 1; }
liste() { "$ruche" list; }
ouverte() { local l; l="$(liste)"; grep -q "^$1  ouverte" <<<"$l"; }
# Lancée par macOS et non par ce terminal, Ruche n'a que ses propres autorisations.
seule() { open -n "$app" --args "$@"; sleep 2; }
js() { osascript -l JavaScript -e "$1" 2>&1; }
pids() { ps -axo pid=,command= | awk -v d="$1" '!/Claude Helper/ && /MacOS\/Claude( |$)/ && ((d == "" && !/--user-data-dir/) || (d != "" && index($0, "config-claude-" d "/"))) {print $1}'; }
devant() { js "ObjC.import('AppKit'); \$.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier"; }
fenetres() { js "ObjC.import('CoreGraphics'); ObjC.deepUnwrap(ObjC.castRefToObject(\$.CGWindowListCopyWindowInfo(1, 0))).filter(w => w.kCGWindowOwnerPID == ${1:-0} && w.kCGWindowLayer == 0 && w.kCGWindowBounds.Width > 200).length"; }
# Clique dans la fenêtre de Ruche, à cette distance de son coin.
clic() { js "ObjC.import('CoreGraphics'); const f = ObjC.deepUnwrap(ObjC.castRefToObject(\$.CGWindowListCopyWindowInfo(1, 0))).find(w => w.kCGWindowOwnerPID == $(pgrep -f "^$ruche" | head -1) && w.kCGWindowLayer == 0).kCGWindowBounds; for (const t of [5, 5, ${3:-1, 2}]) { \$.CGEventPost(0, \$.CGEventCreateMouseEvent(null, t, {x: f.X + $1, y: f.Y + $2}, ${4:-0})); delay(0.1) }"; }

echo "--- Claude Desktop"
sw_vers | tr '\n' ' '; uname -m
adresse="$(curl -fsS https://formulae.brew.sh/api/cask/claude.json | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d["url"], d["sha256"])')"
curl -fsSL -o claude.zip "${adresse% *}"
echo "${adresse#* }  claude.zip" | shasum -a 256 -c || exit 1
ditto -xk claude.zip /Applications
echo "Claude $(defaults read /Applications/Claude.app/Contents/Info CFBundleShortVersionString)"

echo "--- installation"
verifie "installe sans erreur" './installer-mac.sh "$dmg"'
verifie "la fenêtre s'ouvre toute seule" 'attend 15 "[ \"\$(fenetres \$(pgrep -f ^$ruche))\" = 1 ]"'
"$ruche" --version; lipo -archs "$ruche"; du -sh "$app" | cut -f1; ls -l "$dmg" | awk '{print $5 " octets"}'
verifie "l'app est bien signée" 'codesign --verify --strict "$app"'
verifie "aucun blocage de macOS" '! xattr -r "$app" | grep -q quarantine'
photo 1-installee
verifie "suit la langue du Mac, l'anglais" '"$ruche" list | grep -q "^claude  closed"'
"$ruche" settings lang=fr >/dev/null
verifie "passe en français" '"$ruche" list | grep -q "^claude  fermée"'

echo "--- comptes"
verifie "crée Perso" '[ "$("$ruche" new Perso)" = perso ]'
verifie "crée Travail" '[ "$("$ruche" new Travail)" = travail ]'
for id in claude perso travail; do seule launch $id; verifie "ouvre $id" 'attend 30 "ouverte $id"'; done
sleep 8; liste
c="$(pids "")"; p="$(pids perso)"; t="$(pids travail)"
verifie "trois programmes, une fenêtre chacun" '[ "$(fenetres $c)$(fenetres $p)$(fenetres $t)" = 111 ]'
photo 2-trois-comptes
echo "      devant : $(devant), Perso : $p"
"$ruche" launch perso
verifie "rouvrir Perso le montre" 'attend 10 "[ \"\$(devant)\" = $p ]"'
verifie "sans en faire une copie" '[ "$(pids perso)" = "$p" ]'
js "Application('System Events').processes.whose({unixId: $p})[0].windows[0].buttons.whose({subrole: 'AXCloseButton'})[0].click()" >/dev/null; sleep 2
echo "      fenêtres de Perso après la croix : $(fenetres $p)"
if [ "$(fenetres $p)" = 0 ]; then
  seule launch perso
  verifie "sa fenêtre fermée revient" 'attend 8 "[ \"\$(fenetres $p)\" = 1 ]"'
else echo "À savoir, la croix n'a pas pu être essayée"; fi
verifie "un lien ne renvoie pas d'erreur" '"$ruche" launch travail "claude://claude.ai/new?surface=chat&source=desktop_action"'

echo "--- sauvegarde pendant que Claude tourne"
d="$HOME/.config-claude-perso/Claude/claude-code-sessions/a/b"; h="$HOME/.claude/projects/-essai"; mkdir -p "$d" "$h"
echo '{"sessionId":"local_1","cliSessionId":"11111111-1111-4111-8111-111111111111","cwd":"/essai","title":"Essai Mac","createdAt":1798500000000,"lastActivityAt":1798500000000}' > "$d/local_1.json"
echo '{"type":"user","uuid":"u1","timestamp":"2026-12-29T10:00:00Z","message":{"role":"user","content":"Bonjour depuis Mac"}}' > "$h/11111111-1111-4111-8111-111111111111.jsonl"
verifie "sauvegarde terminée" '"$ruche" backup | tee /dev/stderr | grep -q "Sauvegarde terminée"'
rm "$d/local_1.json"
s="$("$ruche" backups | awk '$3 == "perso" {print $4; exit}')"
verifie "refuse de restaurer un compte ouvert" '! "$ruche" restore "$s" && [ ! -e "$d/local_1.json" ]'

echo "--- sauvegarde automatique"
"$ruche" settings backup=3 >/dev/null
verifie "programmée toutes les 3 h" '[ "$(plutil -extract StartInterval raw "$agent")" = 10800 ] && launchctl print "$service" >/dev/null'
avant="$("$ruche" backups | wc -l)"; echo '{"type":"user","uuid":"u2","message":{"role":"user","content":"Encore"}}' >> "$h/11111111-1111-4111-8111-111111111111.jsonl"
launchctl kickstart "$service"
verifie "elle marche" 'attend 15 "launchctl print $service | grep -q \"last exit code = 0\""'
echo "      sauvegardes : $avant puis $("$ruche" backups | wc -l)"
"$ruche" settings backup=0 >/dev/null
verifie "retirée" '[ ! -e "$agent" ] && ! launchctl print "$service" >/dev/null 2>&1'

echo "--- fermeture"
SECONDS=0; "$ruche" close perso
verifie "ferme Perso en $SECONDS s" '! ouverte perso && [ -z "$(pids perso)" ]'
verifie "les autres restent ouverts" 'ouverte claude && ouverte travail'
"$ruche" restore "$s"
verifie "restaure le compte fermé" '[ -e "$d/local_1.json" ]'

echo "--- fenêtre de Ruche"
"$ruche" close claude; "$ruche" close travail
printf 'quit \n' | nc -U -w 1 "${TMPDIR:-/tmp}/ruche.sock"; sleep 2
open "$app"; sleep 5; photo 3-ruche
n="$(pgrep -f "^$ruche" | wc -l | tr -d ' ')"; verifie "une seule Ruche ($n)" '[ "$n" = 1 ]'
echo "      mémoire : $(($(ps -o rss= -p "$(pgrep -f "^$ruche")") / 1024)) Mo"
clic 216 181 "1, 2, 1, 2"; sleep 8
verifie "un double clic ouvre le compte une seule fois ($(pids "" | grep -c .))" '[ "$(pids "" | grep -c .)" = 1 ]'
open "$app"; sleep 1; photo 4-compte-ouvert
"$ruche" launch travail; attend 30 "ouverte travail"; sleep 8; c="$(pids "")"; t="$(pids travail)"
open "$app"; sleep 3; clic 216 181
verifie "le bouton Afficher montre le compte" 'attend 10 "[ \"\$(devant)\" = $c ]"'
open "$app"; sleep 3; clic 120 277 "3, 4" 1; sleep 1; photo 7-menu; clic 180 308
verifie "Nouvelle conversation arrive au bon compte" 'attend 10 "[ \"\$(devant)\" = $t ]" && [ "$(pids travail)" = "$t" ]'
echo "      devant : $(devant), Claude : $c, Travail : $t"; sleep 1; photo 8-nouvelle-conversation
open "$app"; sleep 2
clic 90 713; sleep 2; photo 6-parametres
printf 'quit \n' | nc -U -w 1 "${TMPDIR:-/tmp}/ruche.sock"; sleep 2; "$ruche" settings lang=en >/dev/null
open "$app"; sleep 4; photo 9-anglais; clic 90 713; sleep 2; photo 10-parametres-anglais
printf 'quit \n' | nc -U -w 1 "${TMPDIR:-/tmp}/ruche.sock"; sleep 2; "$ruche" settings lang=fr >/dev/null
open "$app"; sleep 4
"$ruche" --new; sleep 3; photo 5-nouveau-compte

echo "--- mise à jour pendant que Ruche est ouverte"
"$ruche" settings backup=3 >/dev/null; r="$(pgrep -f "^$ruche")"
verifie "installe par-dessus" './installer-mac.sh "$dmg"'
sleep 4
verifie "l'ancienne fenêtre a laissé la place" '! kill -0 $r 2>/dev/null && [ "$(pgrep -f "^$ruche" | grep -c .)" = 1 ]'
verifie "comptes et réglages gardés" 'grep -q ^travail <<<"$(liste)" && launchctl print "$service" >/dev/null'

echo "--- fichier pris avec un navigateur"
"$ruche" settings backup=0 >/dev/null
xattr -w com.apple.quarantine "0081;00000000;Safari;" "$dmg"
echo "      avis de macOS : $(hdiutil attach -nobrowse -readonly -mountpoint /tmp/image "$dmg" >/dev/null; spctl -a -vv /tmp/image/Ruche.app 2>&1 | tr '\n' ' '; hdiutil detach -quiet /tmp/image)"

for x in claude perso travail; do "$ruche" close $x; done
echo "$echecs échec(s)"; [ $echecs = 0 ]
