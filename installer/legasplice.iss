; Installeur de l'application Windows. Construction : voir README.
; La publication GitHub passe la version du tag : ISCC /DAppVersion=x.y.z
#ifndef AppVersion
  #define AppVersion "0.3.0"
#endif

[Setup]
; Même identifiant qu'au temps de « LegaSplice » : l'installeur met cette version à jour.
AppId={{6E0B7C4A-2F6D-4C59-9B0E-8A1D3F52C7E4}
AppName=LegaBrowser
AppVersion={#AppVersion}
DefaultDirName={autopf}\LegaBrowser
DefaultGroupName=LegaBrowser
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\target\installer
OutputBaseFilename=LegaBrowser-Setup-{#AppVersion}
SetupIconFile=..\desktop\assets\lega.ico
UninstallDisplayIcon={app}\LegaBrowser.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; La synchronisation tourne sans fenêtre : il faut pouvoir l'arrêter pour remplacer l'exécutable.
CloseApplications=force

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "fltab"; Description: "Installer l'onglet LegaBrowser et le bouton d'envoi dans FL Studio"; GroupDescription: "FL Studio :"
Name: "fltab\sync"; Description: "Garder l'onglet à jour en arrière-plan (démarre avec Windows)"; GroupDescription: "FL Studio :"
Name: "vst3"; Description: "Installer le plugin LegaBrowser (VST3, Windows demande les droits administrateur)"; GroupDescription: "Plugin :"

[InstallDelete]
Type: files; Name: "{app}\LegaSplice.exe"
Type: files; Name: "{autoprograms}\LegaSplice.lnk"
Type: files; Name: "{autodesktop}\LegaSplice.lnk"

[Files]
Source: "..\target\x86_64-pc-windows-msvc\release\legasplice-desktop.exe"; DestDir: "{app}"; DestName: "LegaBrowser.exe"; Flags: ignoreversion
; Même programme sous un second nom : FL ne passe pas d'argument aux « External tools ».
Source: "..\target\x86_64-pc-windows-msvc\release\legasplice-desktop.exe"; DestDir: "{app}"; DestName: "LegaBrowser Upload.exe"; Flags: ignoreversion
Source: "..\target\plugin\LegaBrowserPlugin_artefacts\Release\VST3\LegaBrowser.vst3\*"; DestDir: "{app}\VST3\LegaBrowser.vst3"; Flags: ignoreversion recursesubdirs createallsubdirs; Tasks: vst3
Source: "..\plugin\LICENSE"; DestDir: "{app}\VST3"; DestName: "LICENSE.txt"; Flags: ignoreversion; Tasks: vst3

[Icons]
Name: "{autoprograms}\LegaBrowser"; Filename: "{app}\LegaBrowser.exe"
Name: "{autoprograms}\LegaBrowser - Envoyer un fichier"; Filename: "{app}\LegaBrowser Upload.exe"
Name: "{autodesktop}\LegaBrowser"; Filename: "{app}\LegaBrowser.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "LegaBrowser Sync"; ValueData: """{app}\LegaBrowser.exe"" --sync"; Flags: uninsdeletevalue; Tasks: fltab\sync
; Valeur créée par le réglage « Démarrer avec Windows » de l'application : à retirer avec elle.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "LegaBrowser"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\LegaBrowser.exe"; Parameters: "--install-fl"; StatusMsg: "Installation de l'onglet FL Studio..."; Flags: runhidden waituntilterminated; Tasks: fltab
Filename: "{app}\LegaBrowser.exe"; Parameters: "--sync"; Flags: nowait; Tasks: fltab\sync
Filename: "{app}\LegaBrowser.exe"; Description: "{cm:LaunchProgram,LegaBrowser}"; Flags: nowait postinstall skipifsilent
; Mise à jour lancée par l'application : elle la rouvre comme elle était.
Filename: "{app}\LegaBrowser.exe"; Flags: nowait; Check: Updating('show')
Filename: "{app}\LegaBrowser.exe"; Parameters: "--hidden"; Flags: nowait; Check: Updating('hidden')

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM LegaBrowser.exe /IM ""LegaBrowser Upload.exe"""; Flags: runhidden; RunOnceId: "StopLegaBrowser"
Filename: "{app}\LegaBrowser.exe"; Parameters: "--uninstall-fl"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveFlTab"

[Code]
function Updating(Mode: String): Boolean;
begin
  Result := ExpandConstant('{param:update|}') = Mode;
end;

// FL Studio réécrit ses onglets et ses « External tools » en se fermant, et verrouille un plugin chargé.
function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID = wpReady) and (WizardIsTaskSelected('fltab') or WizardIsTaskSelected('vst3')) and not WizardSilent then
    while Result and (FindWindowByClassName('TFruityLoopsMainForm') <> 0) do
      Result := MsgBox('Ferme FL Studio pour continuer l''installation, puis clique sur OK.', mbInformation, MB_OKCANCEL) = IDOK;
end;

function Vst3Dir: String;
begin
  Result := ExpandConstant('{commoncf64}\VST3\LegaBrowser.vst3');
end;

// L'installeur reste sans droits administrateur : élevé, il poserait l'onglet FL dans le mauvais profil.
// Seule la copie vers le dossier VST3 standard les demande.
procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('vst3') then
    if not ShellExec('runas', ExpandConstant('{sys}\robocopy.exe'),
        '"' + ExpandConstant('{app}\VST3\LegaBrowser.vst3') + '" "' + Vst3Dir + '" /E /R:0 /W:0',
        '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code >= 8) then
      SuppressibleMsgBox('Le plugin VST3 n''a pas été installé (autorisation refusée ou plugin en cours d''utilisation). Ferme ton DAW et relance l''installeur.', mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Code: Integer;
begin
  if (CurUninstallStep = usUninstall) and DirExists(ExpandConstant('{app}\VST3')) and DirExists(Vst3Dir) then
    if not ShellExec('runas', ExpandConstant('{cmd}'), '/C rmdir /S /Q "' + Vst3Dir + '"',
        '', SW_HIDE, ewWaitUntilTerminated, Code) or DirExists(Vst3Dir) then
      SuppressibleMsgBox('Le plugin VST3 est resté en place : supprime « ' + Vst3Dir + ' » à la main.', mbInformation, MB_OK, IDOK);
end;
