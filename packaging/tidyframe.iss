; TidyFrame - Installer (Inno Setup 6)
; Per-user installation without administrator rights.
; Build: tools\build_installer.bat

#ifndef AppVersion
  #define AppVersion "0.4.5"
#endif
#define AppName "TidyFrame"
#define AppExe "tidyframe.exe"

[Setup]
AppId={{5D1E8C3A-72B4-4F96-A0E5-3C7B19D2E864}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=TidyFrame contributors
AppPublisherURL=https://github.com/wikischwemler-ops/TidyFrame
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
UsePreviousTasks=yes
; Show all pages, even on an update
DisableWelcomePage=no
DisableDirPage=no
DisableProgramGroupPage=no
DisableReadyPage=no
DisableFinishedPage=no
AlwaysShowDirOnReadyPage=yes
AlwaysShowGroupOnReadyPage=yes
ShowLanguageDialog=yes
UsePreviousAppDir=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesEnvironment=yes
OutputDir=..\dist
OutputBaseFilename=TidyFrame-Setup-{#AppVersion}
SetupIconFile=tidyframe.ico
UninstallDisplayIcon={app}\tidyframe.ico
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
WizardSizePercent=110
WizardImageFile=wizard-large-100.bmp,wizard-large-200.bmp
WizardSmallImageFile=wizard-small-100.bmp,wizard-small-200.bmp
WizardImageStretch=no
CloseApplications=yes
LicenseFile=..\LICENSE
InfoBeforeFile=info.txt

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Messages]
en.WelcomeLabel2=This will install [name/ver] on your computer.%n%nTidyFrame sorts photo folders in place: it finds exact duplicates, similar pictures and broken files and moves them into review folders. Nothing is deleted.%n%nIt is recommended that you close other applications before continuing.
de.WelcomeLabel2=Dieser Assistent installiert [name/ver] auf Ihrem Computer.%n%nTidyFrame sortiert Fotoordner an Ort und Stelle: Es findet exakte Duplikate, ähnliche Bilder und defekte Dateien und verschiebt sie in Prüfordner. Es wird nichts gelöscht.%n%nSchließen Sie am besten alle anderen Anwendungen, bevor Sie fortfahren.

[CustomMessages]
en.TaskOptions=Options:
de.TaskOptions=Optionen:
en.TaskPath=Add TidyFrame to the PATH of your user (tidyframe in any command prompt)
de.TaskPath=TidyFrame zum PATH Ihres Benutzers hinzufügen (tidyframe in jeder Eingabeaufforderung)
en.TaskAutostart=Start TidyFrame with Windows
de.TaskAutostart=TidyFrame mit Windows starten

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "{cm:TaskAutostart}"; GroupDescription: "{cm:TaskOptions}"; Flags: unchecked
Name: "addpath"; Description: "{cm:TaskPath}"; GroupDescription: "{cm:TaskOptions}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "tidyframe.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
; Content groups (not in Git, tools\fetch_model.ps1): CLIP ViT-B/32 image encoder (MIT), ONNX Runtime (MIT), DirectML (MIT)
Source: "..\models\clip_vision.onnx"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\onnxruntime.dll"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\onnxruntime-LICENSE.txt"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\onnxruntime-ThirdPartyNotices.txt"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\DirectML.dll"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\DirectML-LICENSE.txt"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\DirectML-ThirdPartyNotices.txt"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "..\models\README.md"; DestDir: "{app}\models"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; Parameters: "--gui"; IconFilename: "{app}\tidyframe.ico"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Parameters: "--gui"; IconFilename: "{app}\tidyframe.ico"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "TidyFrame"; ValueData: """{app}\{#AppExe}"" --gui"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#AppExe}"; Parameters: "--gui"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; Update started from TidyFrame ("Install now", silent): start the new version afterwards.
Filename: "{app}\{#AppExe}"; Parameters: "--gui"; Flags: nowait; Check: WizardSilent

[Code]
const
  EnvKey = 'Environment';

function PathContains(const Dir: String): Boolean;
var
  Path: String;
begin
  Result := False;
  if RegQueryStringValue(HKCU, EnvKey, 'Path', Path) then
    Result := Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(Path) + ';') > 0;
end;

procedure AddToPath(const Dir: String);
var
  Path: String;
begin
  if PathContains(Dir) then Exit;
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Path) then Path := '';
  if (Path <> '') and (Copy(Path, Length(Path), 1) <> ';') then Path := Path + ';';
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Path + Dir);
end;

procedure RemoveFromPath(const Dir: String);
var
  Path: String;
  P: Integer;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Path) then Exit;
  Path := ';' + Path + ';';
  P := Pos(';' + Lowercase(Dir) + ';', Lowercase(Path));
  if P = 0 then Exit;
  Delete(Path, P, Length(Dir) + 1);
  Path := Copy(Path, 2, Length(Path) - 2);
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Path);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    if WizardIsTaskSelected('addpath') then
      AddToPath(ExpandConstant('{app}'))
    else
      RemoveFromPath(ExpandConstant('{app}'));
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
end;
