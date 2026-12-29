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

Start-Process "shell:AppsFolder\$pfn!$(@($m.Package.Applications.Application)[0].Id)"; Start-Sleep 20
Etat 'compte par défaut'; Photo '1-defaut'
Start-Process $exe "--user-data-dir=$env:USERPROFILE\.config-claude-a\Claude"; Start-Sleep 15
Etat 'plus le compte a'; Photo '2-a'
Start-Process $exe "--user-data-dir=$env:USERPROFILE\.config-claude-b\Claude"; Start-Sleep 15
Etat 'plus le compte b'; Photo '3-b'
"--- lien vers a, déjà ouvert"
Start-Process $exe "--user-data-dir=$env:USERPROFILE\.config-claude-a\Claude", 'claude://claude.ai/new'; Start-Sleep 6
Etat 'après le lien'; Photo '4-lien'
"--- fermeture douce de a"
$a = Get-CimInstance Win32_Process -Filter "Name='claude.exe'" | Where-Object { $_.CommandLine -match 'config-claude-a' -and $_.CommandLine -notmatch '--type=' } | Select-Object -First 1
taskkill /PID $a.ProcessId; Start-Sleep 8
Etat 'après fermeture'
Get-ItemProperty 'HKCU:\Software\Classes\claude\shell\open\command' -ErrorAction SilentlyContinue | Format-List '(default)'
