; Installer for Windows, built by package.ps1, which passes the names from app.env.
; Installs for the current user, without administrator rights. Projects live in the user's own
; folders and are never touched, not even when uninstalling.
; Modelled on the installer of Gerbera Studio (MIT, (c) 2026 SolarTrey).

[Setup]
AppId={{{#WindowsId}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#Publisher}
AppPublisherURL={#Homepage}
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
UninstallDisplayIcon={app}\clint.ico
UninstallDisplayName={#AppName}
SetupIconFile={#Stage}\clint.ico
LicenseFile={#Stage}\licenses\LICENSE.txt
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed={#Architecture}
ArchitecturesInstallIn64BitMode={#Architecture}
MinVersion=10.0.17763
PrivilegesRequired=lowest
WizardStyle=modern
CloseApplications=yes
ChangesAssociations=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[InstallDelete]
; Libraries of an older version have other names.
Type: files; Name: "{app}\*.dll"

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\clint.exe"; IconFilename: "{app}\clint.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\clint.exe"; IconFilename: "{app}\clint.ico"; Tasks: desktopicon

[Registry]
; A double-click on a project opens it.
Root: HKA; Subkey: "Software\Classes\.clint"; ValueType: string; ValueData: "Clint.Project"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\Clint.Project"; ValueType: string; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Clint.Project\DefaultIcon"; ValueType: string; ValueData: "{app}\clint.ico"
Root: HKA; Subkey: "Software\Classes\Clint.Project\shell\open\command"; ValueType: string; ValueData: """{app}\clint.exe"" ""%1"""

[Run]
Filename: "{app}\clint.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
