; Reze for Windows installer (Inno Setup 6). Built by the release workflow:
;   ISCC /DVersion=0.9.0-beta.1 /DSource=<folder with Reze.exe, LICENSE.txt, install-kind> /O<out> reze.iss
; Per-user by default (no administrator prompt); "Install for all users" is
; offered when the person can elevate.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Source
  #define Source "."
#endif

[Setup]
AppId={{6B1E3D52-8F0A-4C1B-9E57-5A2D7C4F9E31}
AppName=Reze
AppVersion={#Version}
AppVerName=Reze {#Version}
AppPublisher=Reze
AppPublisherURL=https://reze.agichaos.dev
AppSupportURL=https://github.com/YashMahawa/reze/issues
DefaultDirName={autopf}\Reze
DefaultGroupName=Reze
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
LicenseFile={#Source}\LICENSE.txt
OutputBaseFilename=Reze-{#Version}-windows-x64-setup
SetupIconFile=..\..\desktop\brand\icon.ico
UninstallDisplayIcon={app}\Reze.exe
UninstallDisplayName=Reze
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
ChangesEnvironment=yes
CloseApplications=yes

[Tasks]
Name: desktopicon; Description: "Create a &desktop shortcut"; Flags: unchecked
Name: smdassoc; Description: "Open .reze and .smd notes with Reze"
Name: mdassoc; Description: "Add Reze to ""Open with"" for .md files"

[Files]
Source: "{#Source}\Reze.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\install-kind"; DestDir: "{app}"; Flags: ignoreversion
; `reze` for terminals: a console program that runs Reze.exe and waits.
Source: "{#Source}\bin\reze.exe"; DestDir: "{app}\bin"; Flags: ignoreversion

[Icons]
; The id the app gives its windows, so a pinned shortcut and they are one.
Name: "{autoprograms}\Reze"; Filename: "{app}\Reze.exe"; AppUserModelID: "dev.agichaos.Reze"
Name: "{autodesktop}\Reze"; Filename: "{app}\Reze.exe"; AppUserModelID: "dev.agichaos.Reze"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\Reze.Note"; ValueType: string; ValueName: ""; ValueData: "Reze note"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Reze.Note\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\Reze.exe,0"
Root: HKA; Subkey: "Software\Classes\Reze.Note\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\Reze.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.reze"; ValueType: string; ValueName: ""; ValueData: "Reze.Note"; Flags: uninsdeletevalue; Tasks: smdassoc
Root: HKA; Subkey: "Software\Classes\.smd"; ValueType: string; ValueName: ""; ValueData: "Reze.Note"; Flags: uninsdeletevalue; Tasks: smdassoc
Root: HKA; Subkey: "Software\Classes\.reze\OpenWithProgids"; ValueType: string; ValueName: "Reze.Note"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.smd\OpenWithProgids"; ValueType: string; ValueName: "Reze.Note"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "Reze.Note"; ValueData: ""; Flags: uninsdeletevalue; Tasks: mdassoc
Root: HKA; Subkey: "Software\Classes\Applications\Reze.exe\SupportedTypes"; ValueType: string; ValueName: ".reze"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\Reze.exe\SupportedTypes"; ValueType: string; ValueName: ".smd"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\Reze.exe\SupportedTypes"; ValueType: string; ValueName: ".md"; ValueData: ""

[Run]
Filename: "{app}\Reze.exe"; Description: "Open Reze"; Flags: nowait postinstall skipifsilent

[Code]
// {app}\bin on the PATH of whoever Reze is installed for, and off it again.
procedure EditPath(Add: Boolean);
var
  Root, P: Integer;
  Key, Path, Folder, Rest, Entry, Kept: String;
begin
  if IsAdminInstallMode then
  begin
    Root := HKEY_LOCAL_MACHINE;
    Key := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';
  end
  else
  begin
    Root := HKEY_CURRENT_USER;
    Key := 'Environment';
  end;
  Folder := ExpandConstant('{app}\bin');
  if not RegQueryStringValue(Root, Key, 'Path', Path) then
  begin
    // Never write over a Path that is there but could not be read.
    if RegValueExists(Root, Key, 'Path') then exit;
    Path := '';
  end;
  Rest := Path;
  Kept := '';
  while Rest <> '' do
  begin
    P := Pos(';', Rest);
    if P = 0 then
    begin
      Entry := Rest;
      Rest := '';
    end
    else
    begin
      Entry := Copy(Rest, 1, P - 1);
      Rest := Copy(Rest, P + 1, Length(Rest));
    end;
    if (Entry <> '') and (CompareText(RemoveBackslashUnlessRoot(Entry), Folder) <> 0) then
    begin
      if Kept <> '' then Kept := Kept + ';';
      Kept := Kept + Entry;
    end;
  end;
  if Add then
  begin
    if Kept <> '' then Kept := Kept + ';';
    Kept := Kept + Folder;
  end;
  if Kept <> Path then RegWriteExpandStringValue(Root, Key, 'Path', Kept);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then EditPath(True);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then EditPath(False);
end;
