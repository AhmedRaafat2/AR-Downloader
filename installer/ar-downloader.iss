; Inno Setup script for AR-Downloader (Rust) by Ahmed Raafat

#define MyAppName "AR-Downloader"
#define MyAppVersion "1.0.0"
#define MyAppPublisher "Ahmed Raafat"
#define MyAppURL "https://github.com/AhmedRaafat2/AR-Downloader"
#define MyAppExeName "ar-downloader.exe"

[Setup]
AppId={{8D4F6A2E-9C3B-4E12-A5F1-3A9B7E2C1D04}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
OutputDir=..\dist
OutputBaseFilename=AR-Downloader-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist\AR-Downloader-Portable.exe"; DestDir: "{app}"; DestName: "ar-downloader.exe"; Flags: ignoreversion
Source: "..\dist\ar-host.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\extension\*"; DestDir: "{app}\extension"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
