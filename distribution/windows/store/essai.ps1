# Essaie le paquet MSIX avec le vrai Claude Desktop. Ce script tourne hors du paquet : il voit les vrais fichiers.
#   essai.ps1 DOSSIER_DES_PAQUETS
param([string]$paquets)
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force sortie | Out-Null
$ruche = "$env:LOCALAPPDATA\Microsoft\WindowsApps\ruche.exe"
$tacheNom = 'Ruche, sauvegarde automatique'
$script:echecs = 0
function Verifie($quoi, $ok) { if ($ok) { "OK     $quoi" } else { "ECHEC  $quoi"; $script:echecs++ } }
function Ruche { $o = & $ruche @args 2>&1 | Out-String; $o.Trim() }
function Attends($secondes, [scriptblock]$vrai) { for ($i = 0; $i -lt $secondes * 2; $i++) { if (& $vrai) { return $true }; Start-Sleep -Milliseconds 500 }; $false }
function Ouverte($id) { (Ruche list) -match "(?m)^$id  ouverte" }
function Fenetres { @(Get-Process claude, claude-desktop -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0).Count }
function Tache { Get-ScheduledTask -TaskName $tacheNom -ErrorAction SilentlyContinue }
function Photo($nom) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size)
  $i.Save("$PWD\sortie\$nom.png")
}
function Carte($dossier, $n) {
  New-Item -ItemType Directory -Force $dossier | Out-Null
  "{`"sessionId`":`"local_$n`",`"cliSessionId`":`"11111111-1111-4111-8111-11111111111$n`",`"cwd`":`"C:\\essai`",`"title`":`"Essai $n`",`"createdAt`":1798500000000,`"lastActivityAt`":1798500000000}" | Set-Content -Encoding utf8NoBOM "$dossier\local_$n.json"
  $t = "$env:USERPROFILE\.claude\projects\C--essai"; New-Item -ItemType Directory -Force $t | Out-Null
  '{"type":"user","uuid":"u1","timestamp":"2026-12-29T10:00:00Z","message":{"role":"user","content":"Bonjour depuis Windows"}}' | Set-Content -Encoding utf8NoBOM "$t\11111111-1111-4111-8111-11111111111$n.jsonl"
}
function Sauvegarde($id) { ((Ruche backups) -split "`n" | Where-Object { $_ -match " $id " } | Select-Object -First 1) -replace '^\S+ \S+\s+\S+\s+', '' }

"Windows $([Environment]::OSVersion.Version)"
curl.exe -sSL -o Claude.msix https://claude.ai/api/desktop/win32/x64/msix/latest/redirect
Add-AppxPackage -Path Claude.msix
"Claude $((Get-AppxPackage -Name Claude).Version)"

"--- installation"
Import-Certificate "$paquets\essai.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$premier = Get-ChildItem "$paquets\ruche-essai-1*.msix"
Add-AppxPackage -Path $premier.FullName
$p = Get-AppxPackage SalimNjikam.RucheDesktop
Verifie "paquet installé ($($p.Version))" ([bool]$p)
Verifie 'commande ruche présente' (Test-Path $ruche)
Verifie 'répond à --version' ((Ruche --version) -match '^ruche \d')

"--- comptes"
Verifie 'crée Perso' ((Ruche new Perso) -eq 'perso')
Verifie 'crée Travail' ((Ruche new Travail) -eq 'travail')
foreach ($id in 'claude', 'perso', 'travail') { Ruche launch $id; Verifie "ouvre $id" (Attends 40 { Ouverte $id }) }
Start-Sleep 6; Ruche list
Verifie "trois fenêtres Claude ($(Fenetres))" ((Fenetres) -eq 3)
Photo '1-trois-comptes'
Ruche launch perso; Start-Sleep 3
Verifie 'rouvrir ne crée pas de copie' ((Fenetres) -eq 3)
$reglages = @(Get-ChildItem "$env:APPDATA\Ruche", "$env:LOCALAPPDATA\Packages\$($p.PackageFamilyName)\LocalCache\Roaming\Ruche" -Recurse -File -ErrorAction SilentlyContinue).FullName
"Réglages rangés dans : $($reglages -join ' ; ')"

"--- sauvegarde et restauration"
$dp = "$env:USERPROFILE\.config-claude-perso\Claude\claude-code-sessions\a\b"
$principal = (((Ruche list) -split "`n" | Where-Object { $_ -match '^claude ' }) -replace '^claude\s+\S+\s+', '').Trim()
"Compte principal : $principal"
Verifie 'le dossier du compte principal existe vraiment' (Test-Path $principal)
$dc = "$principal\claude-code-sessions\a\b"
Carte $dp 1; Carte $dc 2
$r = Ruche backup; $r
Verifie 'sauvegarde terminée' ($r -match 'Sauvegarde terminée')
Remove-Item "$dp\local_1.json", "$dc\local_2.json"
Verifie 'refuse de restaurer un compte ouvert' ((Ruche restore (Sauvegarde perso).Trim()) -match 'Ferme d')
Ruche close perso; Verifie 'ferme perso' (-not (Ouverte perso))
Verifie 'les autres restent ouverts' ((Ouverte claude) -and (Ouverte travail))
Ruche restore (Sauvegarde perso).Trim()
Verifie 'restaure perso au bon endroit' (Test-Path "$dp\local_1.json")
Ruche close claude; Verifie 'ferme le compte principal' (-not (Ouverte claude))
Ruche restore (Sauvegarde claude).Trim()
Verifie 'restaure le compte principal au bon endroit' (Test-Path "$dc\local_2.json")
"Copie isolée dans le paquet : $((Get-ChildItem "$env:LOCALAPPDATA\Packages\$($p.PackageFamilyName)\LocalCache" -Recurse -Filter local_2.json -ErrorAction SilentlyContinue).FullName)"

"--- sauvegarde automatique"
Ruche settings backup=3
Verifie 'tâche créée' ((Tache).Triggers[0].Repetition.Interval -eq 'PT3H')
"Commande : $((Tache).Actions[0].Execute)"
$avant = @(Get-ChildItem "$env:USERPROFILE\claude-backups" -Recurse -File).Count
Carte $dp 3
Tache | Start-ScheduledTask; Start-Sleep 8
Verifie "tâche réussie ($((Tache | Get-ScheduledTaskInfo).LastTaskResult))" ((Tache | Get-ScheduledTaskInfo).LastTaskResult -eq 0)
Verifie 'la tâche a ajouté une sauvegarde' (@(Get-ChildItem "$env:USERPROFILE\claude-backups" -Recurse -File).Count -gt $avant)

$xml = [xml](Export-ScheduledTask -TaskName $tacheNom)
$fin = [datetime]$xml.Task.Triggers.TimeTrigger.EndBoundary
Verifie "la tâche s'effacera seule ($fin)" (($fin - (Get-Date)).TotalDays -gt 58 -and $xml.Task.Settings.DeleteExpiredTaskAfter -eq 'PT0S')
(Get-Item "$env:APPDATA\Ruche\tache").LastWriteTime = (Get-Date).AddDays(-8)
Tache | Start-ScheduledTask; Start-Sleep 8
$apres = [datetime]([xml](Export-ScheduledTask -TaskName $tacheNom)).Task.Triggers.TimeTrigger.EndBoundary
Verifie 'une sauvegarde repousse cette date' ($apres -gt $fin)

"--- fenêtre"
Start-Process "shell:AppsFolder\$($p.PackageFamilyName)!Ruche"
Verifie 'ouvre depuis le menu Démarrer' (Attends 15 { [bool](Get-Process ruche -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0) })
Get-Process claude, claude-desktop -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -ne 0 | ForEach-Object { $_.CloseMainWindow() | Out-Null }
Start-Sleep 3; Photo '2-ruche'
Start-Process $ruche; Start-Sleep 4
Verifie 'une seule fenêtre à la fois' (@(Get-Process ruche -ErrorAction SilentlyContinue).Count -eq 1)

"--- mise à jour pendant que Ruche et Travail sont ouverts"
Add-AppxPackage -Path "$paquets\ruche-essai-9.0.0.0.msix" -ForceApplicationShutdown
Verifie 'nouvelle version installée' ((Get-AppxPackage SalimNjikam.RucheDesktop).Version -eq '9.0.0.0')
Verifie 'Travail est resté ouvert' (Ouverte travail)
Verifie 'comptes gardés' ((Ruche list) -match 'perso')
Tache | Start-ScheduledTask; Start-Sleep 6
Verifie 'tâche réussie après mise à jour' ((Tache | Get-ScheduledTaskInfo).LastTaskResult -eq 0)
Ruche close travail

"--- désinstallation"
Get-AppxPackage SalimNjikam.RucheDesktop | Remove-AppxPackage; Start-Sleep 3
Verifie 'commande retirée' (-not (Test-Path $ruche))
Verifie 'comptes et sauvegardes gardés' ((Test-Path "$dp\local_1.json") -and (Test-Path "$env:USERPROFILE\claude-backups"))
"À savoir, tâche de sauvegarde encore là : $([bool](Tache))"
"À savoir, liste des comptes encore là : $(Test-Path "$env:APPDATA\Ruche")"
"$script:echecs échec(s)"
exit $script:echecs
