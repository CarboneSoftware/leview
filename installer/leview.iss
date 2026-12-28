; The installer of Leview (decision 0012). `cargo xtask dist` compiles it with:
;   Version  The version of Leview, such as 1.0.0
;   Files    The folder with everything that is installed
;   Output   The folder for the installer
;   Identity The name by which Windows knows Leview, which the program also has

#ifndef Version
  #error Build it with cargo xtask dist
#endif

[Setup]
; What tells Windows that another version is the same program. It never changes.
AppId={{0B6E3B0F-6C0D-4E0C-9A55-6B7E0E7C51D2}
AppName=Leview
AppVersion={#Version}
AppVerName=Leview {#Version}
AppPublisher=Servaltek
AppPublisherURL=https://github.com/CarboneSoftware/leview
AppSupportURL=https://github.com/CarboneSoftware/leview/issues
AppUpdatesURL=https://github.com/CarboneSoftware/leview/releases
AppCopyright=© 2026 Servaltek. GPL-3.0-or-later
VersionInfoVersion={#Version}
VersionInfoCompany=Servaltek
VersionInfoDescription=Leview
VersionInfoProductName=Leview
; Only for this user, so Windows does not ask for an administrator.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Leview
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.22000
; Leview closes its own windows, so that it can ask about what is not saved: see [Code].
CloseApplications=no
RestartApplications=no
WizardStyle=modern
SetupIconFile=..\crates\leview\assets\icon\leview.ico
UninstallDisplayIcon={app}\leview.exe
UninstallDisplayName=Leview
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Output}
OutputBaseFilename=Leview-{#Version}-setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Messages]
en.BeveledLabel=Made by Servaltek
es.BeveledLabel=Hecho por Servaltek

[CustomMessages]
en.CloseToInstall=Leview is open. To install this version, its windows have to be closed.%n%nClose Leview now?
es.CloseToInstall=Leview está abierto. Para instalar esta versión, hay que cerrar sus ventanas.%n%n¿Cerrar Leview ahora?
en.CloseToUninstall=Leview is open. To uninstall it, its windows have to be closed.%n%nClose Leview now?
es.CloseToUninstall=Leview está abierto. Para desinstalarlo, hay que cerrar sus ventanas.%n%n¿Cerrar Leview ahora?
en.StillOpen=Leview is still open. Close it and try again.
es.StillOpen=Leview sigue abierto. Ciérralo e inténtalo de nuevo.
en.NotRegistered=Leview is installed, but Windows could not be told which files it opens. Run this installer again to repair it.
es.NotRegistered=Leview está instalado, pero no se pudo indicar a Windows qué archivos abre. Ejecuta de nuevo este instalador para repararlo.
en.NotUnregistered=Leview is uninstalled, but part of what Windows knew about it could not be removed. Leview may still appear among the applications that open some files.
es.NotUnregistered=Leview está desinstalado, pero no se pudo quitar todo lo que Windows sabía de él. Puede que Leview siga apareciendo entre las aplicaciones que abren algunos archivos.

[Files]
Source: "{#Files}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; Windows takes from it the name and the icon of Leview for its media controls.
Name: "{userprograms}\Leview"; Filename: "{app}\leview.exe"; AppUserModelID: "{#Identity}"

[Run]
Filename: "{app}\leview.exe"; Description: "{cm:LaunchProgram,Leview}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; The settings and everything else that Leview keeps.
Type: filesandordirs; Name: "{localappdata}\Leview"

[Code]
const
  { Leview may still be saving, and it ends a few seconds after its last window. }
  PatienceMs = 20000;
  StepMs = 250;
  WM_CLOSE = $0010;

var
  { The processes whose windows are closed. }
  Closing: array of DWORD;
  { Whether Windows still knows something of a Leview that is not there any more. }
  IsLeftBehind: Boolean;

function EnumWindows(Each: LongWord; Param: LongInt): LongInt;
  external 'EnumWindows@user32.dll stdcall';
function GetWindowThreadProcessId(Window: HWND; var Process: DWORD): DWORD;
  external 'GetWindowThreadProcessId@user32.dll stdcall';
function IsWindowVisible(Window: HWND): LongInt;
  external 'IsWindowVisible@user32.dll stdcall';

{ Nobody can write in a program that is running. }
function IsOpen: Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  if not FileExists(ExpandConstant('{app}\leview.exe')) then
    exit;
  try
    Stream := TFileStream.Create(ExpandConstant('{app}\leview.exe'), fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
  except
    Result := True;
  end;
end;

{ Returns whether it has ended. }
function WaitForEnd: Boolean;
var
  Waited: Integer;
begin
  Waited := 0;
  while IsOpen and (Waited < PatienceMs) do
  begin
    Sleep(StepMs);
    Waited := Waited + StepMs;
  end;
  Result := not IsOpen;
end;

{ Windows calls it with each window that there is. }
function CloseIfChosen(Window: HWND; Param: LongInt): LongInt;
var
  Process: DWORD;
  Place: Integer;
begin
  { Go on with the next one. }
  Result := 1;
  Process := 0;
  GetWindowThreadProcessId(Window, Process);
  for Place := 0 to GetArrayLength(Closing) - 1 do
    if (Closing[Place] = Process) and (IsWindowVisible(Window) <> 0) then
      PostMessage(Window, WM_CLOSE, 0, 0);
end;

{ Closes all its windows as their button does: Leview can still ask about what is not saved. Another copy of Leview,
  in another folder, is left alone. }
procedure CloseWindows;
var
  Locator, Service, Programs, Item: Variant;
  Place: Integer;
begin
  SetArrayLength(Closing, 0);
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Programs := Service.ExecQuery('SELECT ProcessId, ExecutablePath FROM Win32_Process WHERE Name = ''leview.exe''');
    for Place := 0 to Programs.Count - 1 do
    begin
      Item := Programs.ItemIndex(Place);
      if not VarIsNull(Item.ExecutablePath) then
        if CompareText(Item.ExecutablePath, ExpandConstant('{app}\leview.exe')) = 0 then
        begin
          SetArrayLength(Closing, GetArrayLength(Closing) + 1);
          Closing[GetArrayLength(Closing) - 1] := Item.ProcessId;
        end;
    end;
  except
    Log('The processes could not be read: ' + GetExceptionMessage);
  end;
  if GetArrayLength(Closing) > 0 then
    EnumWindows(CreateCallback(@CloseIfChosen), 0);
end;

{ Returns whether Leview is closed. It closes it only if the user accepts. }
function MakeRoom(Silent: Boolean; Question: String): Boolean;
begin
  Result := not IsOpen;
  if (not Result) and Silent then
  begin
    { Whoever installs without questions has closed it, and it may be about to end. }
    Result := WaitForEnd;
    exit;
  end;
  while not Result do
  begin
    if MsgBox(CustomMessage(Question), mbConfirmation, MB_OKCANCEL) <> IDOK then
      exit;
    CloseWindows;
    Result := WaitForEnd;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not MakeRoom(WizardSilent, 'CloseToInstall') then
    Result := CustomMessage('StillOpen');
end;

{ Runs Leview with an argument that shows nothing, and returns whether it did what it says. }
function Tell(Argument: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{app}\leview.exe'), Argument, '', SW_HIDE, ewWaitUntilTerminated, Code);
  if Result then
    Log('leview.exe ' + Argument + ' ended with ' + IntToStr(Code))
  else
    Log('leview.exe ' + Argument + ' could not start: ' + SysErrorMessage(Code));
  Result := Result and (Code = 0);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    if not Tell('--register') then
      SuppressibleMsgBox(CustomMessage('NotRegistered'), mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  case CurUninstallStep of
    { The user has confirmed, and nothing is removed yet. Abort leaves it so. }
    usAppMutexCheck:
      if not MakeRoom(UninstallSilent, 'CloseToUninstall') then
        Abort;
    { The last moment with a program that can do it. }
    usUninstall:
      IsLeftBehind := not Tell('--unregister');
    usPostUninstall:
      if IsLeftBehind then
        SuppressibleMsgBox(CustomMessage('NotUnregistered'), mbError, MB_OK, IDOK);
  end;
end;
