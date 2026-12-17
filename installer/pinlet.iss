#ifndef AppVersion
  #define AppVersion "1.0.1"
#endif

[Setup]
AppId={{CB8BA46A-E9F7-4B01-9A23-4F62CDB0A834}
AppName=Pinlet
AppVersion={#AppVersion}
DefaultDirName={code:GetDefaultInstallDir}
DefaultGroupName=Pinlet
AllowNoIcons=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ShowLanguageDialog=yes
LanguageDetectionMethod=uilanguage
AppMutex=Local\Pinlet.SingleInstance
UninstallDisplayIcon={app}\pinlet.exe
SetupIconFile=..\assets\icons\app.ico
Compression=lzma2
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=Pinlet-v{#AppVersion}-win64-setup
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimp"; MessagesFile: "compiler:Default.isl,languages\ChineseSimplified.isl"
Name: "chinesetrad"; MessagesFile: "compiler:Default.isl,languages\ChineseTraditional.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\x86_64-pc-windows-msvc\release\pinlet.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Pinlet"; Filename: "{app}\pinlet.exe"
Name: "{group}\{cm:UninstallProgram,Pinlet}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Pinlet"; Filename: "{app}\pinlet.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Pinlet"; Flags: dontcreatekey uninsdeletevalue

[UninstallDelete]
Type: files; Name: "{app}\install_lang.txt"

[Run]
Filename: "{app}\pinlet.exe"; Description: "{cm:LaunchProgram,Pinlet}"; Flags: nowait postinstall skipifsilent

[Code]
function GetDefaultInstallDir(Param: String): String;
begin
  if DirExists('D:\') then
    Result := 'D:\Pinlet'
  else
    Result := 'C:\Pinlet';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  LangFile: String;
  SelectedLang: String;
begin
  if CurStep = ssPostInstall then
  begin
    LangFile := ExpandConstant('{app}\install_lang.txt');
    SelectedLang := ExpandConstant('{language}');
    SaveStringToFile(LangFile, SelectedLang, False);
  end;
end;
