# Essaie Ruche avec le vrai Claude Desktop, sur un Windows neuf et sans compte.
#   essai.ps1 CHEMIN\ruche-windows-x86_64.exe
param([string]$installateur)
$installateur = (Resolve-Path $installateur).Path
$ruche = "$env:LOCALAPPDATA\Programs\Ruche\ruche.exe"
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Ruche.lnk"
function Installe { (Start-Process $installateur '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru -Wait).ExitCode }
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force sortie | Out-Null
$script:echecs = 0
function Verifie($quoi, $ok) { if ($ok) { "OK     $quoi" } else { "ECHEC  $quoi"; $script:echecs++ } }
function Ruche { $o = & $ruche @args 2>&1 | Out-String; $o.Trim() }
function Attends($secondes, [scriptblock]$vrai) { for ($i = 0; $i -lt $secondes * 2; $i++) { if (& $vrai) { return $true }; Start-Sleep -Milliseconds 500 }; $false }
function Ouverte($id) { (Ruche list) -match "(?m)^$id  ouverte" }
function Photo($nom) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size)
  $i.Save("$PWD\sortie\$nom.png")
}

curl.exe -sSL -o Claude.msix https://claude.ai/api/desktop/win32/x64/msix/latest/redirect
Add-AppxPackage -Path Claude.msix
"Claude $((Get-AppxPackage -Name Claude).Version)"

"--- installation"
Verifie 'installe sans erreur' ((Installe) -eq 0)
Verifie 'programme et raccourci présents' ((Test-Path $ruche) -and (Test-Path $menu))
Ruche --version
Verifie "suit la langue de Windows, l'anglais" ((Ruche list) -match '(?m)^claude  closed')
Ruche settings lang=fr
Verifie 'passe en français' ((Ruche list) -match '(?m)^claude  fermée')

"--- comptes"
Verifie 'crée Perso' ((Ruche new Perso) -eq 'perso')
Verifie 'crée Travail' ((Ruche new Travail) -eq 'travail')
foreach ($id in 'claude', 'perso', 'travail') {
  Ruche launch $id
  Verifie "ouvre $id" (Attends 30 { Ouverte $id })
}
Start-Sleep 5
Ruche list
Verifie 'trois fenêtres Claude' (@(Get-Process claude, claude-desktop -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0).Count -eq 3)
Photo '1-trois-comptes'
Ruche launch perso; Start-Sleep 3
Verifie 'rouvrir ne crée pas de copie' (@(Get-Process claude, claude-desktop -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0).Count -eq 3)

"--- sauvegarde pendant que Claude tourne"
$d = "$env:USERPROFILE\.config-claude-perso\Claude\claude-code-sessions\a\b"; New-Item -ItemType Directory -Force $d | Out-Null
$t = "$env:USERPROFILE\.claude\projects\C--essai"; New-Item -ItemType Directory -Force $t | Out-Null
'{"sessionId":"local_1","cliSessionId":"11111111-1111-4111-8111-111111111111","cwd":"C:\\essai","title":"Essai Windows","createdAt":1798500000000,"lastActivityAt":1798500000000}' | Set-Content -Encoding utf8NoBOM "$d\local_1.json"
'{"type":"user","uuid":"u1","timestamp":"2026-12-29T10:00:00Z","message":{"role":"user","content":"Bonjour depuis Windows"}}' | Set-Content -Encoding utf8NoBOM "$t\11111111-1111-4111-8111-111111111111.jsonl"
$r = Ruche backup; $r
Verifie 'sauvegarde terminée' ($r -match 'Sauvegarde terminée')
Remove-Item "$d\local_1.json"
$s = ((Ruche backups) -split "`n" | Where-Object { $_ -match ' perso ' } | Select-Object -First 1) -replace '^\S+ \S+\s+\S+\s+', ''
$r = Ruche restore $s.Trim(); $r
Verifie 'refuse de restaurer un compte ouvert' (($r -match 'Ferme d') -and -not (Test-Path "$d\local_1.json"))

"--- sauvegarde automatique"
Ruche settings backup=3
$tache = Get-ScheduledTask -TaskName 'Ruche, sauvegarde automatique' -ErrorAction SilentlyContinue
Verifie 'tâche créée, toutes les 3 h' ($tache.Triggers[0].Repetition.Interval -eq 'PT3H')
$tache | Start-ScheduledTask; Start-Sleep 6
Verifie 'tâche réussie' (($tache | Get-ScheduledTaskInfo).LastTaskResult -eq 0)
Ruche settings backup=0
Verifie 'tâche retirée' (-not (Get-ScheduledTask -TaskName 'Ruche, sauvegarde automatique' -ErrorAction SilentlyContinue))

"--- fermeture"
function Processus($id) { @(Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match "config-claude-$id" -and $_.Name -match '^claude' }).Count }
Verifie "perso tourne avant ($(Processus perso) processus)" ((Ouverte perso) -and (Processus perso) -gt 0)
$sw = [Diagnostics.Stopwatch]::StartNew(); Ruche close perso
Verifie "ferme perso en $([int]$sw.Elapsed.TotalSeconds) s" (-not (Ouverte perso))
Verifie 'plus aucun processus de perso' (Attends 5 { (Processus perso) -eq 0 })
Verifie 'les autres restent ouverts' ((Ouverte claude) -and (Ouverte travail))

Ruche restore $s.Trim()
Verifie 'restaure le compte fermé' (Test-Path "$d\local_1.json")

"--- fenêtre de Ruche"
'{"windows": "9.9.9"}' | Set-Content -Encoding utf8NoBOM nouvelle.json
$env:RUCHE_VERSION_URL = "file:///$("$PWD".Replace('\', '/'))/nouvelle.json"
$p = Start-Process $ruche -PassThru; Start-Sleep 5
Verifie "fenêtre ouverte, $([int]($p.WorkingSet64/1MB)) Mo" (-not $p.HasExited)
Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(System.IntPtr h, int n); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h);'
$p.Refresh(); [W.U]::ShowWindow($p.MainWindowHandle, 3) | Out-Null; [W.U]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep 2
Photo '2-ruche'
$q = Start-Process $ruche -PassThru; Start-Sleep 3
Verifie 'une seule fenêtre à la fois' ($q.HasExited -and -not $p.HasExited)
$n = Start-Process $ruche '--new' -PassThru; Start-Sleep 3
Photo '3-nouvelle-instance'
Get-Process ruche -ErrorAction SilentlyContinue | Stop-Process; Start-Sleep 2; Ruche settings lang=en
$p = Start-Process $ruche -PassThru; Start-Sleep 5; Photo '6-anglais'
Verifie "s'ouvre en anglais" (-not $p.HasExited)
Ruche settings lang=fr

"--- mise à jour pendant que Ruche est ouverte"
Ruche settings backup=3
Verifie 'installe par-dessus' ((Installe) -eq 0)
Verifie 'Ruche fermée proprement' ($p.HasExited)
Verifie 'comptes et réglages gardés' (((Ruche list) -match 'travail') -and [bool](Get-ScheduledTask -TaskName 'Ruche, sauvegarde automatique' -ErrorAction SilentlyContinue))

"--- écran de connexion"
Ruche close claude; Ruche close travail; Ruche launch perso; Start-Sleep 12
$h = (Get-Process claude, claude-desktop -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1)
(New-Object -ComObject WScript.Shell).AppActivate($h.Id) | Out-Null; [System.Windows.Forms.SendKeys]::SendWait('{TAB}'); Start-Sleep 1; Photo '4-avant'
[System.Windows.Forms.SendKeys]::SendWait('{ENTER}'); Start-Sleep 8; Photo '5-connexion'
Ruche close perso

"--- désinstallation"
Start-Process "$env:LOCALAPPDATA\Programs\Ruche\unins000.exe" '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait; Start-Sleep 3
Verifie 'programme et raccourci retirés' (-not (Test-Path $ruche) -and -not (Test-Path $menu))
Verifie 'tâche retirée avec Ruche' (-not (Get-ScheduledTask -TaskName 'Ruche, sauvegarde automatique' -ErrorAction SilentlyContinue))
Verifie 'réglages et chats gardés' ((Test-Path "$env:APPDATA\Ruche") -and (Test-Path "$d\local_1.json"))
"$script:echecs échec(s)"
exit $script:echecs
