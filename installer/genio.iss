[Setup]
AppId={{8D6B8E54-9F5E-4E2A-9D5A-8B47F0C5A211}
AppName=Minato IOE
AppVersion=0.2.0
AppPublisher=Minato IOE Contributors
DefaultDirName={localappdata}\Programs\MinatoIOE
DefaultGroupName=Minato IOE
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist-installer
OutputBaseFilename=MinatoIOE-Setup-x64
SetupIconFile=..\assets\icons\minato-ioe.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\MinatoIOE.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist-portable\MinatoIOE.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist-portable\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist-portable\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist-portable\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Minato IOE"; Filename: "{app}\MinatoIOE.exe"
Name: "{group}\{cm:UninstallProgram,Minato IOE}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Minato IOE"; Filename: "{app}\MinatoIOE.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\MinatoIOE.exe"; Description: "{cm:LaunchProgram,Minato IOE}"; Flags: nowait postinstall skipifsilent

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: string;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{localappdata}\MinatoIOE');
    if DirExists(DataDir) then
    begin
      if MsgBox('Do you also want to remove your Minato IOE history, config, and local logs at ' + DataDir + '?' + #13#10 +
                '(API keys in Windows Credential Manager are kept unless deleted inside the app.)',
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      begin
        DelTree(DataDir, True, True, True);
      end;
    end;
  end;
end;
