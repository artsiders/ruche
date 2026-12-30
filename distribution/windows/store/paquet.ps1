# Fabrique le paquet MSIX pour le Microsoft Store, et deux copies signées pour les essais.
#   paquet.ps1 DOSSIER_AVEC_RUCHE_EXE
# paquets\ruche-store.msix est à envoyer dans Partner Center : le Store le signe lui-même.
param([string]$source)
$ErrorActionPreference = 'Stop'; $PSNativeCommandUseErrorActionPreference = $true
$ici = $PSScriptRoot
$kit = (Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1).DirectoryName
# Le Store refuse les versions qui commencent par 0 : 0.2.0 devient 1.2.0.0, et 1.0.0 deviendra 2.0.0.0.
$v = [version](Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
$version = "$($v.Major + 1).$($v.Minor).$($v.Build).0"
$modele = Get-Content -Raw "$ici\AppxManifest.xml"
$editeur = [regex]::Match($modele, 'Publisher="([^"]+)"').Groups[1].Value
$cert = New-SelfSignedCertificate -Type Custom -Subject $editeur -KeyUsage DigitalSignature -FriendlyName 'Ruche essai' -CertStoreLocation Cert:\CurrentUser\My -TextExtension '2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}'
New-Item -ItemType Directory -Force paquets | Out-Null
Export-Certificate -Cert $cert -FilePath paquets\essai.cer | Out-Null
foreach ($n in $version, '9.0.0.0') {
  $d = "$PWD\tmp-$n"; New-Item -ItemType Directory -Force $d | Out-Null
  Copy-Item "$source\ruche.exe", "$source\LICENCES-TIERCES.txt", "$ici\images" $d -Recurse
  Copy-Item LICENSE "$d\LICENSE.txt"
  Set-Content -Encoding utf8NoBOM "$d\AppxManifest.xml" $modele.Replace('"VERSION"', "`"$n`"")
  # L'index des images : Windows choisit la bonne taille selon l'écran.
  & "$kit\makepri.exe" createconfig /cf "tmp-$n.xml" /dq fr-FR /o | Out-Null
  # Un seul index : sinon les grandes images vont dans un fichier que seul un « bundle » utilise.
  $x = [xml](Get-Content -Raw "tmp-$n.xml"); $x.resources.RemoveChild($x.resources.packaging) | Out-Null; $x.Save("$PWD\tmp-$n.xml")
  & "$kit\makepri.exe" new /pr $d /cf "tmp-$n.xml" /mn "$d\AppxManifest.xml" /of "$d\resources.pri" /o | Out-Null
  $f = "paquets\ruche-essai-$n.msix"
  & "$kit\makeappx.exe" pack /o /d $d /p $f | Select-Object -Last 1
  if ($n -eq $version) { Copy-Item $f paquets\ruche-store.msix }
  & "$kit\signtool.exe" sign /q /fd SHA256 /sha1 $cert.Thumbprint $f
}
Get-ChildItem paquets | Select-Object Name, Length
