; Installateur Windows de Ferrocube (Inno Setup 6, outil de construction seulement : le jeu reste 100 % Rust).
; Compilé par deploy/release/build-release.ps1 à partir de dist/Ferrocube :
;   ISCC.exe /DAppVersion=0.1.0 deploy/release/ferrocube.iss
; Installation par utilisateur par défaut (sans droits administrateur), raccourcis « Ferrocube » vers le launcher.
; Mise à jour depuis le launcher : /SILENT /SUPPRESSMSGBOXES /NORESTART /MAJ=1 (relance le launcher ensuite).
; Les mondes, réglages et skins restent dans %APPDATA%\.ferrocube (non supprimés à la désinstallation).

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6F3C2A8E-4B1D-4E7A-9C55-0F3E1D2B7A61}
AppName=Ferrocube
AppVersion={#AppVersion}
AppVerName=Ferrocube {#AppVersion}
AppPublisher=Tomy (kofudev)
AppPublisherURL=https://ferrocube.varelia.fr
AppSupportURL=https://github.com/kofudev/minecraft-rust/issues
AppUpdatesURL=https://github.com/kofudev/minecraft-rust/releases
DefaultDirName={autopf}\Ferrocube
DefaultGroupName=Ferrocube
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SourceDir=..\..
OutputDir=dist
OutputBaseFilename=Ferrocube-Setup
SetupIconFile=deploy\release\ferrocube.ico
UninstallDisplayIcon={app}\ferrocube.ico
UninstallDisplayName=Ferrocube
LicenseFile=LICENSE-MIT
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "bureau"; Description: "Créer une icône sur le Bureau"; GroupDescription: "Raccourcis :"

[Files]
Source: "dist\Ferrocube\ferrocube-launcher.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\Ferrocube\ferrocube.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\Ferrocube\ferrocube-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\Ferrocube\LISEZMOI.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\Ferrocube\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\Ferrocube\BIBLIOTHEQUES-TIERCES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "deploy\release\ferrocube.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Ferrocube"; Filename: "{app}\ferrocube-launcher.exe"; WorkingDir: "{app}"; IconFilename: "{app}\ferrocube.ico"; Comment: "Launcher de Ferrocube"
Name: "{group}\Désinstaller Ferrocube"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Ferrocube"; Filename: "{app}\ferrocube-launcher.exe"; WorkingDir: "{app}"; IconFilename: "{app}\ferrocube.ico"; Tasks: bureau

[Run]
Filename: "{app}\ferrocube-launcher.exe"; Description: "Lancer Ferrocube"; Flags: nowait postinstall skipifsilent
; Mise à jour lancée par le launcher (/SILENT /MAJ=1) : on le rouvre une fois les fichiers remplacés.
Filename: "{app}\ferrocube-launcher.exe"; Flags: nowait; Check: EstMiseAJour

[Code]
function EstMiseAJour: Boolean;
begin
  Result := ExpandConstant('{param:MAJ|0}') = '1';
end;
