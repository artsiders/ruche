#!/bin/bash
# Fabrique Ruche.app pour les Mac Apple et Intel, puis l'image disque à distribuer. À lancer sur un Mac.
#   distribution/mac/dmg.sh RUCHE_ARM64 RUCHE_X86_64 DOSSIER_DE_SORTIE
set -euo pipefail
arm="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"; intel="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
out="$(mkdir -p "$3" && cd "$3" && pwd)"
cd "$(dirname "$0")/../.."
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
app="$work/Ruche/Ruche.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/ruche.iconset"

lipo -create "$arm" "$intel" -output "$app/Contents/MacOS/ruche"
chmod 755 "$app/Contents/MacOS/ruche"
sed "s/@VERSION@/$version/" distribution/mac/Info.plist > "$app/Contents/Info.plist"
for t in 16 32 128 256 512; do
  sips -z $t $t distribution/mac/ruche-1024.png --out "$work/ruche.iconset/icon_${t}x$t.png" >/dev/null
  sips -z $((t * 2)) $((t * 2)) distribution/mac/ruche-1024.png --out "$work/ruche.iconset/icon_${t}x$t@2x.png" >/dev/null
done
iconutil -c icns "$work/ruche.iconset" -o "$app/Contents/Resources/ruche.icns"
cp LICENSE "$app/Contents/Resources/"
# Les deux langues de l'app : macOS y accorde aussi ses propres fenêtres, comme le choix d'un dossier.
mkdir "$app/Contents/Resources/en.lproj" "$app/Contents/Resources/fr.lproj"
echo '"CFBundleName" = "Ruche";' > "$app/Contents/Resources/en.lproj/InfoPlist.strings"
echo "\"NSAppleEventsUsageDescription\" = \"Ruche s'en sert pour montrer la fenêtre du compte Claude que tu choisis.\";" > "$app/Contents/Resources/fr.lproj/InfoPlist.strings"
python3 distribution/licences.py aarch64-apple-darwin > "$app/Contents/Resources/LICENCES-TIERCES.txt"
# Signature locale, gratuite : sans elle, un Mac Apple refuse de lancer le programme.
codesign --force --sign - "$app"
codesign --verify --strict "$app"

ln -s /Applications "$work/Ruche/Applications"
hdiutil create -quiet -volname Ruche -srcfolder "$work/Ruche" -format UDZO -ov "$out/ruche-macos.dmg"
cd "$out" && shasum -a 256 ruche-macos.dmg
