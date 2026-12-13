; blumi's installer (Inno Setup 6). Installs for the current user only, with
; no admin prompt, into %LOCALAPPDATA%\Programs\blumi, so blumi can update
; itself there. Registers blumi with Windows as a browser it may offer as the
; default; choosing it stays with the person (Settings › Default apps).
;   iscc /DVersion=0.2.0 /DSource=..\target\release installer\blumi.iss

#ifndef Version
  #define Version "0.1.0"
#endif
#ifndef Source
  #define Source "..\target\release"
#endif

[Setup]
; Tells Windows its browser list changed, so Default apps lists blumi at once.
ChangesAssociations=yes
AppId={{6E2B7A4C-4C1E-4B8E-9A55-1A7C3D0F4E21}
AppName=blumi
AppVersion={#Version}
AppVerName=blumi {#Version}
AppPublisher=blumi
VersionInfoCompany=blumi
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\blumi
; Not the folder the old name (Lull) installed to.
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
DefaultGroupName=blumi
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=blumi-setup-x64
SetupIconFile=..\assets\blumi.ico
UninstallDisplayIcon={app}\blumi.exe
LicenseFile=..\LICENSE
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[InstallDelete]
; What the browser left when it was called Lull.
Type: filesandordirs; Name: "{localappdata}\Programs\Lull"
Type: files; Name: "{autoprograms}\Lull.lnk"
Type: files; Name: "{autodesktop}\Lull.lnk"

[Tasks]
Name: desktopicon; Description: "Put blumi on the desktop"; Flags: unchecked

[Files]
Source: "{#Source}\blumi.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-Search"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\blumi"; Filename: "{app}\blumi.exe"
Name: "{autodesktop}\blumi"; Filename: "{app}\blumi.exe"; Tasks: desktopicon

[Registry]
; The browser entry from when it was called Lull.
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Lull"; ValueType: none; Flags: deletekey
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: none; ValueName: "Lull"; Flags: deletevalue
; The kind of document blumi opens.
Root: HKCU; Subkey: "Software\Classes\LullHTML"; ValueType: string; ValueData: "blumi Document"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\LullHTML\DefaultIcon"; ValueType: string; ValueData: """{app}\blumi.exe"",0"
Root: HKCU; Subkey: "Software\Classes\LullHTML\shell\open\command"; ValueType: string; ValueData: """{app}\blumi.exe"" ""%1"""
; blumi as a browser Windows knows of.
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi"; ValueType: string; ValueData: "blumi"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\DefaultIcon"; ValueType: string; ValueData: """{app}\blumi.exe"",0"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\shell\open\command"; ValueType: string; ValueData: """{app}\blumi.exe"""
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "blumi"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "A small, quiet browser"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\blumi.exe"",0"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "LullHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "LullHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "LullHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "LullHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pdf"; ValueData: "LullHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\blumi\Capabilities\StartMenu"; ValueType: string; ValueName: "StartMenuInternet"; ValueData: "blumi"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "blumi"; ValueData: "Software\Clients\StartMenuInternet\blumi\Capabilities"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\blumi.exe"; Description: "Open blumi"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: files; Name: "{app}\blumi.exe.old"
Type: files; Name: "{app}\blumi.exe.new"
