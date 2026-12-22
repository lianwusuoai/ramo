; Windows 安装程序。由 `cargo xtask bundle` 调用，会传入 Version 和 Release（编译产物目录）。
; 只装给当前用户，不需要管理员权限；不抢 .xmind 的默认打开程序。
[Setup]
AppId={{6E0B2C5D-8F43-4B7A-9D1E-52A7C3F01B66}
AppName=Ramo
AppVersion={#Version}
AppPublisher=Ramo
AppPublisherURL=https://github.com/wang5333/ramo
DefaultDirName={autopf}\Ramo
DefaultGroupName=Ramo
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#Release}
OutputBaseFilename=Ramo-setup
SetupIconFile=..\crates\desktop\assets\icon.ico
UninstallDisplayIcon={app}\Ramo.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh"; MessagesFile: "compiler:Default.isl,chinese.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "nl"; MessagesFile: "compiler:Languages\Dutch.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Release}\Ramo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Release}\mm.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Ramo"; Filename: "{app}\Ramo.exe"
Name: "{autodesktop}\Ramo"; Filename: "{app}\Ramo.exe"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\Ramo.xmind"; ValueType: string; ValueData: "Xmind Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Ramo.xmind\DefaultIcon"; ValueType: string; ValueData: "{app}\Ramo.exe,0"
Root: HKA; Subkey: "Software\Classes\Ramo.xmind\shell\open\command"; ValueType: string; ValueData: """{app}\Ramo.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.xmind\OpenWithProgids"; ValueType: string; ValueName: "Ramo.xmind"; ValueData: ""; Flags: uninsdeletevalue

[Run]
Filename: "{app}\Ramo.exe"; Description: "{cm:LaunchProgram,Ramo}"; Flags: nowait postinstall skipifsilent
