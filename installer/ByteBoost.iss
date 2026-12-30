#ifndef AppVersion
  #define AppVersion "2.0.0"
#endif

[Setup]
AppId={{4F76C6D8-9689-4B16-B620-0E8F91956D82}
AppName=ByteBoost
AppVersion={#AppVersion}
AppVerName=ByteBoost {#AppVersion}
AppPublisher=biztype
AppPublisherURL=https://biztype.tech/
AppSupportURL=https://github.com/biztype/byteboost/issues
AppUpdatesURL=https://github.com/biztype/byteboost/releases
DefaultDirName={localappdata}\Programs\ByteBoost
DefaultGroupName=ByteBoost
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
; Makes Windows drop its saved copy of the old icon.
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no
UninstallDisplayName=ByteBoost
UninstallDisplayIcon={app}\ByteBoost.exe
SetupIconFile=..\native\assets\byteboost.ico
WizardImageFile=wizard-large.bmp
WizardSmallImageFile=wizard-small.bmp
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
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"
Name: "startup"; Description: "Start ByteBoost minimized when I sign in to Windows (so the browser button always works)"; GroupDescription: "Browser downloads:"

[Files]
Source: "..\Build\ByteBoost.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\Build\extension\*"; DestDir: "{app}\extension"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\release\README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{group}\ByteBoost"; Filename: "{app}\ByteBoost.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\ByteBoost"; Filename: "{app}\ByteBoost.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "ByteBoost"; ValueData: """{app}\ByteBoost.exe"" --minimized"; Flags: uninsdeletevalue; Tasks: startup
; Installing again with the box unticked turns it off.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "ByteBoost"; Flags: deletevalue; Tasks: not startup
; ByteBoost registers itself so its extension can start it (native/src/wake.rs); removed with it.
Root: HKCU; Subkey: "Software\Google\Chrome\NativeMessagingHosts\tech.biztype.byteboost"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Edge\NativeMessagingHosts\tech.biztype.byteboost"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\tech.biztype.byteboost"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Chromium\NativeMessagingHosts\tech.biztype.byteboost"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Vivaldi\NativeMessagingHosts\tech.biztype.byteboost"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Opera Software\NativeMessagingHosts\tech.biztype.byteboost"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\Mozilla\NativeMessagingHosts\tech.biztype.byteboost"; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\ByteBoost.exe"; Description: "Launch ByteBoost"; Flags: nowait postinstall skipifsilent
Filename: "{app}\extension\INSTALL.txt"; Description: "Show how to add the download button to my browser"; Flags: shellexec nowait postinstall skipifsilent

[Code]
{ The marker native/src/instance.rs holds while ByteBoost is open. }
const
  RunningMarker = 'Local\ByteBoost.SingleInstance';

{ Asks for ByteBoost to be closed; False if the person cancels (always, when silent). }
function WaitUntilClosed(const Message: String): Boolean;
begin
  Result := True;
  while Result and CheckForMutexes(RunningMarker) do
    Result := SuppressibleMsgBox(Message, mbInformation, MB_OKCANCEL, IDCANCEL) = IDOK;
end;

function InitializeUninstall(): Boolean;
begin
  Result := WaitUntilClosed('ByteBoost is running. Right-click its icon by the clock and choose Quit, then click OK to uninstall.');
end;

{ Setup closes the installed copy by itself. A copy run from another folder, such as
  Downloads, would keep the new one from opening. }
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    WaitUntilClosed('Another copy of ByteBoost is still running. Right-click its icon by the clock and choose Quit, then click OK so the installed one can start.');
end;
