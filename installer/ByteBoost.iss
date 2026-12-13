#ifndef AppVersion
  #define AppVersion "1.0.1"
#endif

[Setup]
AppId={{4F76C6D8-9689-4B16-B620-0E8F91956D82}
AppName=ByteBoost
AppVersion={#AppVersion}
AppVerName=ByteBoost {#AppVersion}
AppPublisher=biztype
AppPublisherURL=https://biztype.tech/
AppSupportURL=https://github.com/biztype/download-manager/issues
AppUpdatesURL=https://github.com/biztype/download-manager/releases
DefaultDirName={localappdata}\Programs\ByteBoost
DefaultGroupName=ByteBoost
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
CloseApplications=yes
RestartApplications=no
UninstallDisplayName=ByteBoost
UninstallDisplayIcon={app}\ByteBoost.exe
SetupIconFile=..\native\assets\byteboost.ico
OutputDir=..\Build\release
OutputBaseFilename=ByteBoost-{#AppVersion}-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
VersionInfoVersion={#AppVersion}
VersionInfoCompany=biztype
VersionInfoDescription=ByteBoost Setup
VersionInfoProductName=ByteBoost
VersionInfoProductVersion={#AppVersion}

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "..\Build\ByteBoost.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\Build\extension\*"; DestDir: "{app}\extension"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\release\README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{group}\ByteBoost"; Filename: "{app}\ByteBoost.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\ByteBoost"; Filename: "{app}\ByteBoost.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\ByteBoost.exe"; Description: "Launch ByteBoost"; Flags: nowait postinstall skipifsilent
