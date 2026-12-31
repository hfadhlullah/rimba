; Rimba's installer: target\setup\Rimba-Setup-x64.exe from target\Rimba-windows-x64 (build.ps1).
;   ISCC.exe /DVersion=1.2.3 tools\windows\installer.iss
; For the person who runs it, no administrator needed. The program goes to
; %LOCALAPPDATA%\Programs\Rimba. The data in %LOCALAPPDATA%\Rimba is not touched, neither by an
; update nor when Rimba is removed.
; "Update now" (crates\rimba\src\update.rs) runs it without questions and with /UPDATE=1: it waits
; for Rimba to close, and starts it again whether or not the new version could be put in place.

#ifndef Source
  #define Source "..\..\target\Rimba-windows-x64"
#endif
#ifndef Output
  #define Output "Rimba-Setup-x64"
#endif

[Setup]
AppId={{B1F0C6B4-3D0E-4C57-9E3C-6E0B4B8B7A51}
AppName=Rimba
AppVersion={#Version}
AppVerName=Rimba
AppPublisher=Rimba
AppPublisherURL=https://rimba.sarahdigital.id
VersionInfoVersion={#Version}
VersionInfoDescription=Rimba installer
DefaultDirName={localappdata}\Programs\Rimba
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=..\..\target\setup
OutputBaseFilename={#Output}
SetupIconFile=..\..\assets\icons\rimba.ico
UninstallDisplayIcon={app}\rimba.exe
UninstallDisplayName=Rimba
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
LZMANumBlockThreads=4
; Rimba is asked to close below, in words of its own.
CloseApplications=no
RestartApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Messages]
FinishedLabelNoIcons=Rimba is installed.
FinishedLabel=Rimba is installed. You find it in the Start menu.
ConfirmUninstall=Remove Rimba from this computer?%n%nYour tabs, favorites, Box and settings stay in %LOCALAPPDATA%\Rimba, for when you install it again. Delete that folder yourself if you want them gone.

[Tasks]
Name: "desktopicon"; Description: "Put an icon on the desktop"; Flags: unchecked

[InstallDelete]
; What an older version had and this one has not. Only folders and files of Rimba's own.
Type: filesandordirs; Name: "{app}\ui"
Type: filesandordirs; Name: "{app}\locales"
Type: filesandordirs; Name: "{app}\filters"
Type: filesandordirs; Name: "{app}\licenses"
Type: filesandordirs; Name: "{app}\extensions\rimba-vault"
Type: filesandordirs; Name: "{app}\vaultwarden"
Type: files; Name: "{app}\*.pak"

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{userprograms}\Rimba"; Filename: "{app}\rimba.exe"; AppUserModelID: "Rimba.Browser"
Name: "{userdesktop}\Rimba"; Filename: "{app}\rimba.exe"; AppUserModelID: "Rimba.Browser"; Tasks: desktopicon

[Run]
Filename: "{app}\rimba.exe"; Description: "Open Rimba"; Flags: nowait postinstall skipifsilent

[Code]
const
  Running = 'Rimba.Running';

var
  Installed: Boolean;

function Updating: Boolean;
begin
  Result := ExpandConstant('{param:UPDATE|0}') = '1';
end;

{ The program's files can be replaced: no process of Rimba's still holds them. }
function Free(Name: String): Boolean;
var
  F: TFileStream;
begin
  Result := True;
  if FileExists(Name) then
    try
      F := TFileStream.Create(Name, fmOpenReadWrite or fmShareExclusive);
      F.Free;
    except
      Result := False;
    end;
end;

function Closed(Folder: String; Seconds: Integer): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 0 to Seconds * 5 do
  begin
    Result := not CheckForMutexes(Running) and Free(Folder + '\rimba.exe') and Free(Folder + '\rimba.dll')
      and Free(Folder + '\libcef.dll') and Free(Folder + '\vaultwarden\vaultwarden.exe');
    if Result then
      Exit;
    Sleep(200);
  end;
end;

function WaitForRimba(Folder: String; Silent: Boolean): Boolean;
begin
  if Silent then
    Result := Closed(Folder, 60)
  else
  begin
    Result := Closed(Folder, 1);
    while not Result do
    begin
      if MsgBox('Rimba is open. Close it, then choose OK.', mbInformation, MB_OKCANCEL) <> IDOK then
        Exit;
      Result := Closed(Folder, 5);
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not WaitForRimba(ExpandConstant('{app}'), WizardSilent) then
    Result := 'Rimba is still open. Close it and start the installer again.';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    Installed := True;
end;

{ After an update Rimba opens again, the old one too if the new one could not be put in place: it
  says how it went. }
procedure DeinitializeSetup;
var
  Code: Integer;
  Name: String;
begin
  if Updating then
  begin
    Name := ExpandConstant('{localappdata}\Programs\Rimba\rimba.exe');
    if not Installed then
      Log('The update was not installed');
    Exec(Name, '', '', SW_SHOWNORMAL, ewNoWait, Code);
  end;
end;

function InitializeUninstall: Boolean;
begin
  Result := WaitForRimba(ExpandConstant('{app}'), UninstallSilent);
end;
