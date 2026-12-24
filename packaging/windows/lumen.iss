; Lumen's Windows installer (Inno Setup 6).
;
; Build: ISCC.exe /DAppVersion=1.2 /DSourceDir=<folder with lumen.exe, team.key, tools\> /O<out> lumen.iss
;
; - Installs for the current user only (no admin password). The person picks the folder, on any
;   drive (C:, D:, ...). Lumen updates itself by replacing its own files, so the folder must be one
;   they can write to; a protected folder such as C:\Program Files is refused with a message.
; - Start menu shortcut always; desktop shortcut ticked by default.
; - Listed in Settings > Apps, so it uninstalls the usual way.
; - Lumen's own updater runs this installer with /VERYSILENT /DIR="<the current folder>".

#ifndef AppVersion
  #define AppVersion "0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\Lumen"
#endif

[Setup]
; Never change AppId: it is how an update finds the installed copy.
AppId={{7C3F2A9E-4B1D-4E8A-9C55-2F6D8B1A0E47}
AppName=Lumen
AppVersion={#AppVersion}
AppVerName=Lumen {#AppVersion}
AppPublisher=Lumen
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\Lumen
DefaultGroupName=Lumen
DisableProgramGroupPage=yes
; Always ask where to install (an update run from Lumen passes /DIR and is silent).
DisableDirPage=no
UsePreviousAppDir=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=Lumen-Setup
SetupIconFile=..\..\assets\app-icon\lumen.ico
UninstallDisplayIcon={app}\lumen.exe
UninstallDisplayName=Lumen
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; Lumen is closed by the updater before this runs; a by-hand install asks to close it. A silent
; update closes what still holds Lumen's files (force) instead of giving up.
CloseApplications=force
RestartApplications=no
; Always a log (%TEMP%\Setup Log <date> #nnn.txt), so a failed update can be looked into.
SetupLogging=yes

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"

[Files]
Source: "{#SourceDir}\lumen.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\team.key"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#SourceDir}\tools\*"; DestDir: "{app}\tools"; Flags: ignoreversion recursesubdirs skipifsourcedoesntexist

[Icons]
Name: "{autoprograms}\Lumen"; Filename: "{app}\lumen.exe"
Name: "{autodesktop}\Lumen"; Filename: "{app}\lumen.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\lumen.exe"; Description: "Open Lumen"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What Lumen itself leaves beside the program (update leftovers). Settings in %APPDATA%\Lumen stay.
Type: filesandordirs; Name: "{app}\.lumen-update"
Type: files; Name: "{app}\.lumen.exe.old"
Type: files; Name: "{app}\.lumen-update.log"
Type: files; Name: "{app}\.lumen-update-result.txt"

[Code]
// Lumen 1.1 to 1.3 passed their folder in Windows' long form (/DIR="\\?\D:\...", "\\?\UNC\..."),
// which the folder check refuses ("?"), so their updates never installed. The usual form instead,
// before the folder is checked.
function PlainDir(Dir: String): String;
begin
  Result := Dir;
  if Copy(Result, 1, 8) = '\\?\UNC\' then
    Result := '\\' + Copy(Result, 9, Length(Result))
  else if Copy(Result, 1, 4) = '\\?\' then
    Result := Copy(Result, 5, Length(Result));
end;

procedure InitializeWizard;
begin
  WizardForm.DirEdit.Text := PlainDir(WizardForm.DirEdit.Text);
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpSelectDir then
    WizardForm.DirEdit.Text := PlainDir(WizardForm.DirEdit.Text);
end;

// A silent update (run by Lumen's updater once Lumen has closed): wait until nothing runs from
// Lumen's folder any more, closing the tunnel helper (tools\cloudflared.exe) if it outlived Lumen,
// so every file can be replaced. Up to a minute. The update folder is left out: this installer runs
// from it (1.4 waited the whole minute for itself).
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
  Script: String;
begin
  Result := '';
  if not WizardSilent then
    Exit;
  Script := '$d = ''' + AddBackslash(ExpandConstant('{app}')) + '''; ' +
    'for ($i = 0; $i -lt 60; $i++) { ' +
    '$p = @(Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith($d, [StringComparison]::OrdinalIgnoreCase) ' +
    '-and -not $_.Path.StartsWith($d + ''.lumen-update\'', [StringComparison]::OrdinalIgnoreCase) }); ' +
    'if ($p.Count -eq 0) { break }; ' +
    '$p | Where-Object { $_.ProcessName -eq ''cloudflared'' } | Stop-Process -Force -ErrorAction SilentlyContinue; ' +
    'Start-Sleep -Seconds 1 }; Start-Sleep -Seconds 1';
  Exec('powershell.exe', '-NoProfile -NonInteractive -WindowStyle Hidden -Command "' + Script + '"', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

// Lumen must be able to write to its own folder to update itself.
function NextButtonClick(CurPageID: Integer): Boolean;
var
  Probe: String;
begin
  Result := True;
  if CurPageID = wpSelectDir then
  begin
    if not DirExists(WizardDirValue) then
      if not ForceDirectories(WizardDirValue) then
      begin
        MsgBox('Lumen can''t be installed in this folder: you don''t have permission to write there.' #13#10 #13#10 'Choose a folder of your own, for example D:\Lumen.', mbError, MB_OK);
        Result := False;
        Exit;
      end;
    Probe := AddBackslash(WizardDirValue) + '.lumen-write-test';
    if SaveStringToFile(Probe, 'x', False) then
      DeleteFile(Probe)
    else
    begin
      MsgBox('Lumen can''t be installed in this folder: you don''t have permission to write there, and Lumen needs to update its own files.' #13#10 #13#10 'Choose a folder of your own, for example D:\Lumen.', mbError, MB_OK);
      Result := False;
    end;
  end;
end;
