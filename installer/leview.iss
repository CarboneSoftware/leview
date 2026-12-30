; The installer of Leview (decision 0012). `cargo xtask dist` compiles it with:
;   Version  The version of Leview, such as 1.0.0
;   Files    The folder with everything that is installed
;   Output   The folder for the installer
;   Identity The name by which Windows knows Leview, which the program also has
;   Trial    Only for the tests of the updates (cargo xtask update-trial): another program, in another folder, that
;            touches nothing of the Leview of the user

#ifndef Version
  #error Build it with cargo xtask dist
#endif

; It also makes unins000.exe, which is installed. Its licence is that of this version.
#if Ver != EncodeVer(6, 7, 3)
  #pragma warning "Write the version of Inno Setup and its licence in native/libraries.toml, and the version here"
#endif

#ifndef Trial
  #define Name "Leview"
  #define Installer "Leview-" + Version + "-setup"
  ; What tells Windows that another version is the same program. It never changes.
  #define Id "{{0B6E3B0F-6C0D-4E0C-9A55-6B7E0E7C51D2}"
#else
  #define Name "Leview update trial"
  ; Never that of the ones that are signed.
  #define Installer "Leview-update-trial-" + Version + "-setup"
  #define Id "{{5D0C41A7-3A0B-4E57-8F0B-2C1B7C9A9E11}"
#endif

[Setup]
AppId={#Id}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher=Servaltek
AppPublisherURL=https://github.com/CarboneSoftware/leview
AppSupportURL=https://github.com/CarboneSoftware/leview/issues
AppUpdatesURL=https://github.com/CarboneSoftware/leview/releases
AppCopyright=© 2026 Servaltek. GPL-3.0-or-later
VersionInfoVersion={#Version}
VersionInfoCompany=Servaltek
VersionInfoDescription={#Name}
VersionInfoProductName={#Name}
; Only for this user, so Windows does not ask for an administrator.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#Name}
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.22000
; Leview closes its own windows, so that it can ask about what is not saved: see [Code].
CloseApplications=no
RestartApplications=no
; Once the files begin to change, they all do. If something fails, [Code] puts back those that there were.
AllowCancelDuringInstall=no
WizardStyle=modern
SetupIconFile=..\crates\leview\assets\icon\leview.ico
UninstallDisplayIcon={app}\leview.exe
UninstallDisplayName={#Name}
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Output}
OutputBaseFilename={#Installer}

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
en.NoCopy=The version that is installed could not be kept in case something fails. Look at whether there is room in the disk, and try again.
es.NoCopy=No se pudo guardar la versión instalada por si algo falla. Mira si queda espacio en el disco e inténtalo de nuevo.
en.StillOpen=Leview is still open. Close it and try again.
es.StillOpen=Leview sigue abierto. Ciérralo e inténtalo de nuevo.
en.NotRegistered=Leview is installed, but Windows could not be told which files it opens. Run this installer again to repair it.
es.NotRegistered=Leview está instalado, pero no se pudo indicar a Windows qué archivos abre. Ejecuta de nuevo este instalador para repararlo.
en.NotUnregistered=Leview is uninstalled, but part of what Windows knew about it could not be removed. Leview may still appear among the applications that open some files.
es.NotUnregistered=Leview está desinstalado, pero no se pudo quitar todo lo que Windows sabía de él. Puede que Leview siga apareciendo entre las aplicaciones que abren algunos archivos.

[InstallDelete]
; The names with which Setup writes the files before it puts them in their place. They stay if it is stopped by force.
Type: files; Name: "{app}\is-*.tmp"

[Files]
; The program goes last: until it changes, Leview is of the version of before, although the computer goes off in the middle.
Source: "{#Files}\*"; Excludes: "leview.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Files}\leview.exe"; DestDir: "{app}"; Flags: ignoreversion

#ifndef Trial
[Icons]
; Windows takes from it the name and the icon of Leview for its media controls.
Name: "{userprograms}\Leview"; Filename: "{app}\leview.exe"; AppUserModelID: "{#Identity}"
#endif

#ifndef Trial
[Run]
Filename: "{app}\leview.exe"; Description: "{cm:LaunchProgram,Leview}"; Flags: nowait postinstall skipifsilent
#endif

[UninstallDelete]
; The settings and everything else that it keeps. A trial has its own.
Type: filesandordirs; Name: "{localappdata}\{#Name}"
; What an installation that did not end may have left.
Type: filesandordirs; Name: "{app}\previous"
Type: files; Name: "{app}\is-*.tmp"

[Code]
const
  { Leview may still be saving, and it ends a few seconds after its last window. }
  PatienceMs = 20000;
  StepMs = 250;
  WM_CLOSE = $0010;
  { The class of the window that nobody sees and that a Leview in the background has. It is the one of
    crates/leview-win/src/background.rs. }
  HiddenClass = 'LeviewBackground';

var
  { The processes of the Leview that is in this folder. }
  Closing: array of DWORD;
  { Whether what Windows is asked for now is to close the windows that the user sees, or only to look for them. }
  ClosesVisible: Boolean;
  { Whether any of those was found. }
  HasVisible: Boolean;
  { Whether Windows still knows something of a Leview that is not there any more. }
  IsLeftBehind: Boolean;
  { There is a copy of the files of the version of before, which are being replaced. }
  IsReplacing: Boolean;

function EnumWindows(Each: LongWord; Param: LongInt): LongInt;
  external 'EnumWindows@user32.dll stdcall';
function GetWindowThreadProcessId(Window: HWND; var Process: DWORD): DWORD;
  external 'GetWindowThreadProcessId@user32.dll stdcall';
function IsWindowVisible(Window: HWND): LongInt;
  external 'IsWindowVisible@user32.dll stdcall';
function GetClassName(Window: HWND; Name: String; Size: Integer): Integer;
  external 'GetClassNameW@user32.dll stdcall';

{ Nobody can write in a program that is running, nor in a library that one uses. }
function IsUsed(Name: String): Boolean;
var
  Stream: TFileStream;
begin
  Result := False;
  Name := ExpandConstant('{app}\') + Name;
  if not FileExists(Name) then
    exit;
  try
    Stream := TFileStream.Create(Name, fmOpenReadWrite or fmShareExclusive);
    Stream.Free;
  except
    Result := True;
  end;
end;

{ Whether something of Leview is running: its windows, the processes that work for them, or FFmpeg. }
function IsOpen: Boolean;
begin
  Result := IsUsed('leview.exe') or IsUsed('ffmpeg.exe') or IsUsed('ffprobe.exe') or IsUsed('libmpv-2.dll');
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

{ Whether it is a process of the Leview that is in this folder. }
function IsChosen(Process: DWORD): Boolean;
var
  Place: Integer;
begin
  Result := False;
  for Place := 0 to GetArrayLength(Closing) - 1 do
    if Closing[Place] = Process then
      Result := True;
end;

function ClassOf(Window: HWND): String;
begin
  SetLength(Result, 256);
  SetLength(Result, GetClassName(Window, Result, 256));
end;

{ Windows calls it with each window that there is. }
function LookForVisible(Window: HWND; Param: LongInt): LongInt;
var
  Process: DWORD;
begin
  { Go on with the next one. }
  Result := 1;
  Process := 0;
  GetWindowThreadProcessId(Window, Process);
  if (IsWindowVisible(Window) <> 0) and IsChosen(Process) then
  begin
    HasVisible := True;
    if ClosesVisible then
      PostMessage(Window, WM_CLOSE, 0, 0);
  end;
end;

{ The same, for those that nobody sees. }
function CloseHidden(Window: HWND; Param: LongInt): LongInt;
var
  Process: DWORD;
begin
  Result := 1;
  Process := 0;
  GetWindowThreadProcessId(Window, Process);
  if IsChosen(Process) then
    if ClassOf(Window) = HiddenClass then
      PostMessage(Window, WM_CLOSE, 0, 0);
end;

{ Finds the processes of this Leview. Another copy of it, in another folder, is left alone. }
procedure ChooseProcesses;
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
end;

{ Whether the user sees any window of Leview. If it `Closes` them, it is as their button does: Leview can still ask about
  what is not saved. }
function FindVisible(Closes: Boolean): Boolean;
begin
  ChooseProcesses;
  ClosesVisible := Closes;
  HasVisible := False;
  if GetArrayLength(Closing) > 0 then
    EnumWindows(CreateCallback(@LookForVisible), 0);
  Result := HasVisible;
end;

{ A Leview in the background has nothing to save. With this it ends, or it does when its last window closes. }
procedure LeaveBackground;
begin
  ChooseProcesses;
  if GetArrayLength(Closing) > 0 then
    EnumWindows(CreateCallback(@CloseHidden), 0);
end;

{ Returns whether Leview is closed. It closes its windows only if the user accepts. One without windows is not asked about. }
function MakeRoom(Silent: Boolean; Question: String): Boolean;
begin
  Result := not IsOpen;
  if (not Result) and Silent then
  begin
    { Whoever installs without questions has closed it, and it may be about to end. }
    LeaveBackground;
    Result := WaitForEnd;
    exit;
  end;
  if (not Result) and not FindVisible(False) then
  begin
    LeaveBackground;
    Result := WaitForEnd;
  end;
  while not Result do
  begin
    if MsgBox(CustomMessage(Question), mbConfirmation, MB_OKCANCEL) <> IDOK then
      exit;
    LeaveBackground;
    FindVisible(True);
    Result := WaitForEnd;
  end;
end;

{ Whether both are there with the same content. }
function AreSame(One, Other: String): Boolean;
begin
  try
    Result := GetSHA256OfFile(One) = GetSHA256OfFile(Other);
  except
    Result := False;
  end;
end;

{ Copies the files of a folder, but not its folders, to another one. Returns whether all of them are there. }
function CopyFiles(Source, Target: String): Boolean;
var
  Found: TFindRec;
begin
  Result := True;
  if not FindFirst(Source + '\*', Found) then
    exit;
  try
    repeat
      if Found.Attributes and FILE_ATTRIBUTE_DIRECTORY = 0 then
        if not (FileCopy(Source + '\' + Found.Name, Target + '\' + Found.Name, False)
          { One that nobody can write in may not have changed. }
          or AreSame(Source + '\' + Found.Name, Target + '\' + Found.Name)) then
        begin
          Log('It could not be copied: ' + Source + '\' + Found.Name);
          Result := False;
        end;
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

{ Setup does not put back a file that it has replaced, so a failure half-way would leave a program with the libraries of
  another version. If there is no Leview yet, there is nothing to keep. }
function KeepPrevious: Boolean;
var
  Previous: String;
begin
  Result := True;
  if not FileExists(ExpandConstant('{app}\leview.exe')) then
    exit;
  Previous := ExpandConstant('{app}\previous');
  DelTree(Previous, True, True, True);
  Result := ForceDirectories(Previous) and CopyFiles(ExpandConstant('{app}'), Previous);
  if Result then
    IsReplacing := True
  else
    DelTree(Previous, True, True, True);
end;

{ The copy stays if something cannot be put back, and whoever installs again has everything right. }
procedure BringPreviousBack;
var
  Previous: String;
begin
  Previous := ExpandConstant('{app}\previous');
  if CopyFiles(Previous, ExpandConstant('{app}')) then
    DelTree(Previous, True, True, True);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not MakeRoom(WizardSilent, 'CloseToInstall') then
    Result := CustomMessage('StillOpen')
  else if not KeepPrevious then
    Result := CustomMessage('NoCopy');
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
#ifndef Trial
var
  Code: Integer;
#endif
begin
  if CurStep <> ssPostInstall then
    exit;
  { Every file is in its place. }
  IsReplacing := False;
  DelTree(ExpandConstant('{app}\previous'), True, True, True);
#ifndef Trial
  if not Tell('--register') then
    SuppressibleMsgBox(CustomMessage('NotRegistered'), mbError, MB_OK, IDOK);
  { Ready for the first file. It ends at once if the user has turned that off. After an update, --after-update does it. }
  if ExpandConstant('{param:AFTERUPDATE|0}') <> '1' then
    if not Exec(ExpandConstant('{app}\leview.exe'), '--background', '', SW_HIDE, ewNoWait, Code) then
      Log('leview.exe --background could not start: ' + SysErrorMessage(Code));
#endif
end;

{ The last thing that happens, whatever came of it. When it is Leview who has started this to update itself, the windows that
  there were come back. If it was cancelled or it failed, they do in the version that was there. }
procedure DeinitializeSetup;
var
  Leview: String;
  Code: Integer;
begin
  if IsReplacing then
    BringPreviousBack;
  if ExpandConstant('{param:AFTERUPDATE|0}') <> '1' then
    exit;
  try
    Leview := ExpandConstant('{app}\leview.exe');
  except
    { It has ended before it knew where Leview is. }
    Leview := ExpandConstant('{localappdata}\Programs\{#Name}\leview.exe');
  end;
  if not Exec(Leview, '--after-update', '', SW_SHOWNORMAL, ewNoWait, Code) then
    Log(Leview + ' could not start: ' + SysErrorMessage(Code));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  case CurUninstallStep of
    { The user has confirmed, and nothing is removed yet. Abort leaves it so. }
    usAppMutexCheck:
      if not MakeRoom(UninstallSilent, 'CloseToUninstall') then
        Abort;
#ifndef Trial
    { The last moment with a program that can do it. }
    usUninstall:
      IsLeftBehind := not Tell('--unregister');
#endif
    usPostUninstall:
      if IsLeftBehind then
        SuppressibleMsgBox(CustomMessage('NotUnregistered'), mbError, MB_OK, IDOK);
  end;
end;
