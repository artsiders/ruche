# Regarde comment le vrai Claude Desktop se comporte : où il est, où vont ses données, et si deux copies s'ouvrent.
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force sortie | Out-Null
function Photo($nom) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size)
  $i.Save("$PWD\sortie\$nom.png")
}
function Etat($titre) {
  "=== $titre"
  Get-CimInstance Win32_Process -Filter "Name='claude.exe'" | Where-Object { $_.CommandLine -notmatch '--type=' } |
    ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }
  Get-Process claude -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | ForEach-Object { "fenêtre $($_.Id) '$($_.MainWindowTitle)'" }
  foreach ($d in "$env:APPDATA\Claude", "$env:LOCALAPPDATA\Packages\$pfn\LocalCache\Roaming\Claude", "$env:USERPROFILE\.config-claude-a\Claude", "$env:USERPROFILE\.config-claude-b\Claude") {
    if (Test-Path $d) { "$d : $((Get-ChildItem -Force $d).Name -join ' ')" } else { "$d : absent" }
    $l = Join-Path $d 'lockfile'
    if (Test-Path $l) { try { [IO.File]::Open($l, 'Open', 'Read', 'ReadWrite').Close(); "  lockfile lisible" } catch { "  lockfile verrouillé : $($_.Exception.InnerException.GetType().Name)" } }
  }
}
(Get-CimInstance Win32_OperatingSystem).Caption
curl.exe -sSL -o Claude.msix -w "%{http_code} %{size_download}`n" https://claude.ai/api/desktop/win32/x64/msix/latest/redirect
"signature : $((Get-AuthenticodeSignature Claude.msix).SignerCertificate.Subject)"
Add-AppxPackage -Path Claude.msix
$p = Get-AppxPackage -Name Claude; $pfn = $p.PackageFamilyName
$p | Format-List Name, Version, PackageFamilyName, InstallLocation, SignatureKind
[xml]$m = Get-AppxPackageManifest $p
$m.Package.Applications.Application | ForEach-Object { "appli $($_.Id) $($_.Executable)" }
$m.Package.InnerXml -split '(?=<)' | Select-String 'Protocol|ExecutionAlias|Virtualization|AppExecution' | ForEach-Object { "$_" }
Get-ChildItem -Recurse $p.InstallLocation -Filter *.exe | ForEach-Object { $_.FullName }
$exe = Get-ChildItem -Recurse $p.InstallLocation -Filter claude.exe | Where-Object FullName -match '\\app\\' | Select-Object -First 1 -Expand FullName
"exe : $exe"

Start-Process "shell:AppsFolder\$pfn!$(@($m.Package.Applications.Application)[0].Id)"; Start-Sleep 15
"=== verrous du compte par défaut"
Get-ChildItem -Recurse -Force -ErrorAction SilentlyContinue $env:LOCALAPPDATA, $env:APPDATA -Include lockfile, claude_desktop_config.json, '.user-data-left*' | ForEach-Object { $_.FullName }
foreach ($d in "$env:LOCALAPPDATA\Claude-Data", "$env:LOCALAPPDATA\Claude") { "$d :"; Get-ChildItem -Force $d -ErrorAction SilentlyContinue | ForEach-Object { "  $($_.Name)" } }
Get-Content -Raw "$env:LOCALAPPDATA\Packages\$pfn\LocalCache\Roaming\Claude\.user-data-left*"
"=== lancement par le nom claude-desktop.exe, et par un lien sans préciser"
(Get-Command claude-desktop.exe).Source
Start-Process claude-desktop.exe "--user-data-dir=$env:USERPROFILE\.config-claude-a\Claude"; Start-Sleep 10
Etat 'alias'
"=== sans nouveau dossier créé d'avance ni droits : lancement depuis un programme lancé par le Claude par défaut"
"=== fermeture"
$a = Get-CimInstance Win32_Process -Filter "Name='claude.exe'" | Where-Object { $_.CommandLine -match 'config-claude-a' -and $_.CommandLine -notmatch '--type=' } | Select-Object -First 1
$g = Get-Process -Id $a.ProcessId; "CloseMainWindow $($g.CloseMainWindow())"; Start-Sleep 5; "encore là : $(-not $g.HasExited)"
taskkill /PID $a.ProcessId; Start-Sleep 5; "encore là après taskkill : $(-not $g.HasExited)"
taskkill /F /T /PID $a.ProcessId; Start-Sleep 2; Etat 'après arrêt forcé'
