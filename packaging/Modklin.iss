[Setup]
AppId=Cashoffi.Modklin
AppName=Modklin
AppPublisher=Cashoffi
AppPublisherURL=https://github.com/Cashoffi/Modklin
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}.0
VersionInfoCompany=Cashoffi
VersionInfoDescription=Modklin Setup
VersionInfoProductName=Modklin
VersionInfoProductVersion={#AppVersion}.0
VersionInfoProductTextVersion={#AppVersion}
VersionInfoCopyright=© 2026 Cashoffi
DefaultDirName={localappdata}\Programs\Modklin
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\Modklin.exe
SetupIconFile=..\assets\modklin.ico
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputBaseFilename=Modklin-Setup-{#AppVersion}-x64

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Binary}"; DestDir: "{app}"; DestName: "Modklin.exe"; Flags: ignoreversion
Source: "..\LICENSE.md"; DestDir: "{app}"
Source: "..\LICENSE.ru.md"; DestDir: "{app}"
Source: "..\README.md"; DestDir: "{app}"
Source: "..\README.ru.md"; DestDir: "{app}"
Source: "{#Notice}"; DestDir: "{app}"; DestName: "NOTICE.txt"
Source: "..\assets\*-OFL.txt"; DestDir: "{app}\assets"
Source: "..\assets\fonts.md"; DestDir: "{app}\assets"
Source: "..\assets\prism-icons.md"; DestDir: "{app}\assets"

[Icons]
Name: "{userprograms}\Modklin"; Filename: "{app}\Modklin.exe"
Name: "{userdesktop}\Modklin"; Filename: "{app}\Modklin.exe"; Tasks: desktopicon
