; What Inno Setup makes the installer for Windows of. packaging/build.sh says
; the Version and in which folder the Stage of the files is.

[Setup]
; By this an installer knows an older Nova that is there, so it stays the same.
AppId=NovaEDA.Nova
AppName=Nova
AppVersion={#Version}
AppVerName=Nova {#Version}
AppPublisher=NovaEDA
AppPublisherURL=https://github.com/NovaEDA/NovaEDA
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Nova
DisableProgramGroupPage=yes
; Only for the one who installs it, so nobody has to be an administrator.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile={#Stage}\nova.ico
UninstallDisplayIcon={app}\nova-app.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes

[Files]
Source: "{#Stage}\nova-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\nova.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Nova"; Filename: "{app}\nova-app.exe"

[Run]
Filename: "{app}\nova-app.exe"; Description: "{cm:LaunchProgram,Nova}"; Flags: nowait postinstall skipifsilent
