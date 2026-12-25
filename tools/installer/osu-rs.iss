; Inno Setup script for the osu-pure installer. Build:
;   ISCC.exe /DSrc=<package folder> /DAppVer=<version> /O<out dir> tools\installer\osu-rs.iss
; <package folder> is the output of tools/make-pack.py: osu-pure.exe, README.txt and the licences. Nothing of ppy's is
; packaged: the game extracts lazer's resources from the player's own lazer install on first launch.
; Installs per user (no admin) into %LOCALAPPDATA%\Programs\osu-pure.
;
; File types: .osz (beatmap sets) and .osk (skins) are registered per user under HKCU\Software\Classes (no admin).
; osu-pure always gets its own ProgID and is listed under "Open with" (OpenWithProgids), so it is offered next to
; osu!stable / osu!lazer. It becomes the default for an extension only when nothing owns that extension yet
; (Check: NobodyOwns): the installer never takes .osz/.osk from another program. Uninstall removes only osu-pure's own keys.
; A running osu-pure takes the file from a second launch (src/handoff.rs): no second window.
; The game tells an installed copy from a portable one by the unins000.exe this script makes beside the exe: keep Uninstallable on.

#ifndef AppVer
  #define AppVer "0.0.0"
#endif

[Setup]
AppId={{9DAE3817-229F-4E87-ABDC-6F829D0D78C3}
AppName=osu-rs Pure
AppVersion={#AppVer}
AppVerName=osu-rs Pure {#AppVer}
AppPublisher=nevihub
DefaultDirName={localappdata}\Programs\osu-pure
DefaultGroupName=osu-pure
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputBaseFilename=osu-pure-setup
SetupIconFile=..\..\crates\osu-app\assets\icon.ico
UninstallDisplayIcon={app}\osu-pure.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Uninstallable (the default) writes unins000.exe beside the exe: that file is how the game knows it is an installed copy.
Uninstallable=yes
; Tells Explorer to refresh file types after install and uninstall (the [Registry] section's associations).
ChangesAssociations=yes
; An update runs while the old exe may still be on its way out: let Setup close it. It is never restarted by Setup itself ([Run] below does that).
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Src}\osu-pure.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Src}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Src}\LICENSES\*"; DestDir: "{app}\LICENSES"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#Src}\README.txt"; DestDir: "{app}"; Flags: ignoreversion

[Registry]
; The ProgIDs: what "open" does for a file of each type.
Root: HKCU; Subkey: "Software\Classes\osu-pure.osz"; ValueType: string; ValueName: ""; ValueData: "osu! beatmap set"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\osu-pure.osz\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\osu-pure.exe,0"
Root: HKCU; Subkey: "Software\Classes\osu-pure.osz\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\osu-pure.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\osu-pure.osk"; ValueType: string; ValueName: ""; ValueData: "osu! skin"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\osu-pure.osk\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\osu-pure.exe,0"
Root: HKCU; Subkey: "Software\Classes\osu-pure.osk\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\osu-pure.exe"" ""%1"""
; Offered under "Open with" for each extension; this never changes the current default.
Root: HKCU; Subkey: "Software\Classes\.osz\OpenWithProgids"; ValueType: string; ValueName: "osu-pure.osz"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\.osk\OpenWithProgids"; ValueType: string; ValueName: "osu-pure.osk"; ValueData: ""; Flags: uninsdeletevalue
; Default only when no program owns the extension (machine-wide or per user).
Root: HKCU; Subkey: "Software\Classes\.osz"; ValueType: string; ValueName: ""; ValueData: "osu-pure.osz"; Flags: uninsdeletevalue; Check: NobodyOwns('.osz')
Root: HKCU; Subkey: "Software\Classes\.osk"; ValueType: string; ValueName: ""; ValueData: "osu-pure.osk"; Flags: uninsdeletevalue; Check: NobodyOwns('.osk')

[Icons]
Name: "{group}\osu-pure"; Filename: "{app}\osu-pure.exe"; WorkingDir: "{app}"
Name: "{group}\Uninstall osu-pure"; Filename: "{uninstallexe}"
Name: "{userdesktop}\osu-pure"; Filename: "{app}\osu-pure.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\osu-pure.exe"; Description: "{cm:LaunchProgram,osu-pure}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
; After a silent update that the player clicked ("Update ready to install. Click to restart!"): start osu-pure again as the user who ran Setup.
Filename: "{app}\osu-pure.exe"; WorkingDir: "{app}"; Flags: nowait runasoriginaluser skipifnotsilent; Check: WantsRelaunch

[Code]
// True when neither HKCU nor HKLM Software\Classes\<ext> names a default handler other than osu-pure itself (an update
// that finds its own ProgID there keeps the default; the key is rewritten with the same value).
function NobodyOwns(Ext: String): Boolean;
var
  Owner: String;
begin
  Result := True;
  if RegQueryStringValue(HKCU, 'Software\Classes\' + Ext, '', Owner) and (Owner <> '') and (Copy(Owner, 1, 9) <> 'osu-pure.') then Result := False
  else if RegQueryStringValue(HKLM, 'Software\Classes\' + Ext, '', Owner) and (Owner <> '') then Result := False;
end;

function WantsRelaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;
