#define Product "NeriPlayer Native (GPUI)"
#define Version "0.1.0"
[Setup]
AppId=io.neriplayer.Native
AppName={#Product}
AppVersion={#Version}
AppPublisher=zoinve
AppPublisherURL=https://github.com/zoinve/NeriPlayer-Desktop
DefaultDirName={localappdata}\Programs\NeriPlayer Native
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
MinVersion=10.0
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\NeriPlayer.exe
SetupIconFile=..\..\src-tauri\icons\icon.ico
OutputDir=dist
OutputBaseFilename=NeriPlayer-Native-{#Version}-win-x64-Setup
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
VersionInfoVersion={#Version}.0
[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
[Files]
Source: "{#Payload}\NeriPlayer\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs
[Icons]
Name: "{userprograms}\{#Product}"; Filename: "{app}\NeriPlayer.exe"
Name: "{userdesktop}\{#Product}"; Filename: "{app}\NeriPlayer.exe"; Tasks: desktopicon
[Run]
Filename: "{app}\NeriPlayer.exe"; Description: "{cm:LaunchProgram,{#Product}}"; Flags: nowait postinstall skipifsilent
