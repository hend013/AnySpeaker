; Pass AppVersion and the clean staging folder (Payload) from packaging/build.py.
[Setup]
AppId=app.anyspeaker.desktop
AppName=AnySpeaker
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}
AppPublisher=AnySpeaker contributors
AppPublisherURL=https://github.com/hend013/AnySpeaker
AppSupportURL=https://github.com/hend013/AnySpeaker/issues
AppUpdatesURL=https://github.com/hend013/AnySpeaker/releases/latest
SetupIconFile=..\..\assets\anyspeaker.ico
UninstallDisplayIcon={app}\AnySpeaker.exe
UninstallDisplayName=AnySpeaker
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\AnySpeaker
WizardStyle=modern
DisableWelcomePage=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
RestartApplications=no
SolidCompression=yes

[Files]
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\AnySpeaker"; Filename: "{app}\AnySpeaker.exe"; WorkingDir: "{app}"

[Run]
Filename: "{app}\AnySpeaker.exe"; Description: "Launch AnySpeaker"; Flags: postinstall nowait skipifsilent
