# Fabrique un paquet MSIX d'essai, signé avec un certificat jetable. Le Store, lui, signe à sa façon.
#   paquet.ps1 DOSSIER_AVEC_RUCHE_EXE
param([string]$source)
$ErrorActionPreference = 'Stop'; $PSNativeCommandUseErrorActionPreference = $true
$ici = $PSScriptRoot; $editeur = 'CN=Ruche essai'
$kit = (Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1).DirectoryName
$base = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
$cert = New-SelfSignedCertificate -Type Custom -Subject $editeur -KeyUsage DigitalSignature -FriendlyName 'Ruche essai' -CertStoreLocation Cert:\CurrentUser\My -TextExtension '2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}'
New-Item -ItemType Directory -Force paquets | Out-Null
Export-Certificate -Cert $cert -FilePath paquets\essai.cer | Out-Null
foreach ($variante in 'normal', 'etendu') {
  foreach ($version in "$base.0", '9.0.0.0') {
    $d = "tmp-$variante-$version"; New-Item -ItemType Directory -Force $d | Out-Null
    Copy-Item "$source\ruche.exe", "$source\LICENCES-TIERCES.txt", "$ici\images" $d -Recurse
    Copy-Item LICENSE "$d\LICENSE.txt"
    $m = (Get-Content -Raw "$ici\AppxManifest.xml").Replace('Name="NOM"', 'Name="SalimNjikam.RucheEssai"').Replace('"EDITEUR"', "`"$editeur`"").Replace('"VERSION"', "`"$version`"")
    if ($variante -eq 'etendu') {
      $m = $m.Replace('<!--etendu:proprietes-->', '<desktop6:FileSystemWriteVirtualization>disabled</desktop6:FileSystemWriteVirtualization>').Replace('<!--etendu:capacite-->', '<rescap:Capability Name="unvirtualizedResources" />')
    }
    Set-Content -Encoding utf8NoBOM "$d\AppxManifest.xml" $m
    $f = "paquets\ruche-$variante-$version.msix"
    & "$kit\makeappx.exe" pack /o /d $d /p $f | Select-Object -Last 1
    & "$kit\signtool.exe" sign /q /fd SHA256 /sha1 $cert.Thumbprint $f
  }
}
Get-ChildItem paquets | Select-Object Name, Length
