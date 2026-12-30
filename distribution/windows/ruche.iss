; Installateur Windows de Ruche, pour la personne connectée, sans droits administrateur.
;   iscc /DVersion=0.1.1 ruche.iss      (ruche.exe et LICENCES-TIERCES.txt dans ..\..\sortie)
#ifndef Version
  #error Indique la version : iscc /DVersion=x.y.z ruche.iss
#endif

[Setup]
AppId={{6E0B6C1D-6F0E-4B53-9C0B-52A6B9E7C1D4}
AppName=Ruche
AppVersion={#Version}
AppVerName=Ruche {#Version}
AppPublisher=Salim Njikam
AppPublisherURL=https://ruche.altplus.dev
AppSupportURL=https://github.com/artsiders/ruche/issues
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Ruche
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
WizardStyle=modern
SetupIconFile=ruche.ico
UninstallDisplayIcon={app}\ruche.exe
UninstallDisplayName=Ruche
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\..\sortie
OutputBaseFilename=ruche-windows-x86_64

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\..\sortie\ruche.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\sortie\LICENCES-TIERCES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Ruche"; Filename: "{app}\ruche.exe"
Name: "{autodesktop}\Ruche"; Filename: "{app}\ruche.exe"; Tasks: desktopicon

[Run]
; Réapplique les réglages déjà choisis, dont la sauvegarde automatique.
Filename: "{app}\ruche.exe"; Parameters: "settings"; Flags: runhidden
Filename: "{app}\ruche.exe"; Description: "{cm:LaunchProgram,Ruche}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Les comptes, les chats, les sauvegardes et les réglages restent.
Filename: "{sys}\schtasks.exe"; Parameters: "/Delete /F /TN ""Ruche, sauvegarde automatique"""; Flags: runhidden; RunOnceId: "sauvegarde"
