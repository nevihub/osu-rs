; Inno Setup script for the osu-rs installer. Build:
;   ISCC.exe /DSrc=<package folder> /DAppVer=<version> /O<out dir> tools\installer\osu-rs.iss
; <package folder> is the output of tools/make-pack.py: osu-rs.exe, README.txt and the licences. Nothing of ppy's is
; packaged: the game extracts lazer's resources from the player's own lazer install on first launch.
; Installs per user (no admin) into %LOCALAPPDATA%\Programs\osu-rs.
;
; The game updates itself with this installer: after it has quit, it runs the new osu-rs-setup.exe as
;   osu-rs-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /CLOSEAPPLICATIONS [/RELAUNCH=1]
; Setup then installs over the existing folder (the previous folder and tasks are reused) and, with /RELAUNCH=1 (the player clicked
; "Update ready to install"), starts osu-rs again. Without it (the update was applied on a normal quit) nothing starts.
; The game tells an installed copy from a portable one by the unins000.exe this script makes beside the exe: keep Uninstallable on.

#ifndef AppVer
  #define AppVer "0.0.0"
#endif

[Setup]
AppId={{6C1E3F2A-8B5D-4E7A-9C2F-0D4B7A1E5F93}
AppName=osu-rs
AppVersion={#AppVer}
AppVerName=osu-rs {#AppVer}
AppPublisher=osu-rs
DefaultDirName={localappdata}\Programs\osu-rs
DefaultGroupName=osu-rs
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputBaseFilename=osu-rs-setup
SetupIconFile=..\..\crates\osu-app\assets\icon.ico
UninstallDisplayIcon={app}\osu-rs.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Uninstallable (the default) writes unins000.exe beside the exe: that file is how the game knows it is an installed copy.
Uninstallable=yes
; An update runs while the old exe may still be on its way out: let Setup close it. It is never restarted by Setup itself ([Run] below does that).
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Src}\osu-rs.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Src}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Src}\LICENSES\*"; DestDir: "{app}\LICENSES"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#Src}\README.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\osu-rs"; Filename: "{app}\osu-rs.exe"; WorkingDir: "{app}"
Name: "{group}\Uninstall osu-rs"; Filename: "{uninstallexe}"
Name: "{userdesktop}\osu-rs"; Filename: "{app}\osu-rs.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\osu-rs.exe"; Description: "{cm:LaunchProgram,osu-rs}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
; After a silent update that the player clicked ("Update ready to install. Click to restart!"): start osu-rs again as the user who ran Setup.
Filename: "{app}\osu-rs.exe"; WorkingDir: "{app}"; Flags: nowait runasoriginaluser skipifnotsilent; Check: WantsRelaunch

[Code]
function WantsRelaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;
