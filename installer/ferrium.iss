; Copyright (C) 2026 PierrunoYT
; SPDX-License-Identifier: GPL-3.0-or-later
;
; Inno Setup script. Build it with installer/build.ps1, which passes in the defines used here.

#if Ver < EncodeVer(6, 3, 0)
  #error Ferrium needs Inno Setup 6.3 or later
#endif

[Setup]
; Identifies Ferrium to Windows. Never change it, or updates install a second copy.
AppId={{31EF7846-B13B-4B7E-A7FD-5A41BEB10289}
AppName=Ferrium
AppVersion={#Version}
AppPublisher=PierrunoYT
AppPublisherURL=https://github.com/PierrunoYT/ferrium-browser
AppSupportURL=https://github.com/PierrunoYT/ferrium-browser/issues
AppCopyright=Copyright (C) 2026 PierrunoYT
VersionInfoVersion={#Version}
; Installs for the current user, without administrator rights. The browser profile is in
; {localappdata}\Ferrium, so the program must not be installed there.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Ferrium
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
SetupIconFile={#Icon}
UninstallDisplayIcon={app}\ferrium.exe
UninstallDisplayName=Ferrium
OutputBaseFilename=Ferrium-Setup
Compression=lzma2
SolidCompression=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[CustomMessages]
en.InstallingWebView2=Installing the Microsoft Edge WebView2 Runtime...
de.InstallingWebView2=Microsoft Edge WebView2 Runtime wird installiert...
en.WebView2Failed=Ferrium needs the Microsoft Edge WebView2 Runtime, which could not be installed. Check your internet connection and try again.
de.WebView2Failed=Ferrium benötigt die Microsoft Edge WebView2 Runtime, die nicht installiert werden konnte. Prüfen Sie die Internetverbindung und versuchen Sie es erneut.
en.ProfileFolder=Ferrium keeps your browsing data in this folder. Go back and choose another one.
de.ProfileFolder=Ferrium speichert in diesem Ordner Ihre Browserdaten. Gehen Sie zurück und wählen Sie einen anderen.
en.CloseFerrium=Ferrium is still running. Close it, then try again.
de.CloseFerrium=Ferrium läuft noch. Schließen Sie es und versuchen Sie es erneut.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\LICENSE-EXCEPTION.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Ferrium"; Filename: "{app}\ferrium.exe"
Name: "{autodesktop}\Ferrium"; Filename: "{app}\ferrium.exe"; Tasks: desktopicon

; Has Windows offer Ferrium as default browser. Only the user can choose it, in the settings of Windows.
[Registry]
Root: HKCU; Subkey: "Software\Classes\FerriumHTML"; ValueType: string; ValueData: "Ferrium HTML Document"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\FerriumHTML\DefaultIcon"; ValueType: string; ValueData: "{app}\ferrium.exe,0"
Root: HKCU; Subkey: "Software\Classes\FerriumHTML\shell\open\command"; ValueType: string; ValueData: """{app}\ferrium.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium"; ValueType: string; ValueData: "Ferrium"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\DefaultIcon"; ValueType: string; ValueData: "{app}\ferrium.exe,0"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\shell\open\command"; ValueType: string; ValueData: """{app}\ferrium.exe"""
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Ferrium"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "A small, simple web browser"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\ferrium.exe,0"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\Capabilities\Startmenu"; ValueType: string; ValueName: "StartMenuInternet"; ValueData: "Ferrium"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "FerriumHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "FerriumHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\Capabilities\FileAssociations"; ValueType: string; ValueName: ".htm"; ValueData: "FerriumHTML"
Root: HKCU; Subkey: "Software\Clients\StartMenuInternet\Ferrium\Capabilities\FileAssociations"; ValueType: string; ValueName: ".html"; ValueData: "FerriumHTML"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Ferrium"; ValueData: "Software\Clients\StartMenuInternet\Ferrium\Capabilities"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\ferrium.exe"; Description: "{cm:LaunchProgram,Ferrium}"; Flags: nowait postinstall skipifsilent

[Code]
const
  // Microsoft's documented key for detecting the runtime, and its small online installer.
  WebView2Key = 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  WebView2Url = 'https://go.microsoft.com/fwlink/p/?LinkId=2124703';
  WebView2Setup = 'MicrosoftEdgeWebview2Setup.exe';

// Version 92 is the first with everything Ferrium cannot start without (ICoreWebView2Settings4).
function HasWebView2(const RootKey: Integer): Boolean;
var
  Text: String;
  Version: Int64;
begin
  Result := RegQueryStringValue(RootKey, WebView2Key, 'pv', Text)
    and StrToVersion(Text, Version)
    and (ComparePackedVersion(Version, PackVersionComponents(92, 0, 902, 49)) >= 0);
end;

function WebView2Installed: Boolean;
begin
  Result := HasWebView2(HKLM32) or HasWebView2(HKCU);
end;

// Whether Microsoft has signed this file, and nobody has changed it since.
function IsFromMicrosoft(const FileName: String): Boolean;
var
  ExitCode: Integer;
  Name, Command: String;
begin
  Name := FileName;
  StringChangeEx(Name, '''', '''''', True);
  // Started by PowerShell 7, Windows PowerShell would otherwise look for its modules in the wrong place.
  Command := '$env:PSModulePath = "$PSHOME\Modules"; '
    + '$signature = Get-AuthenticodeSignature -LiteralPath ''' + Name + '''; '
    + 'if ($signature.Status -ne ''Valid'' -or '
    + '$signature.SignerCertificate.Subject -notmatch ''(^|, )O=Microsoft Corporation(,|$)'') { exit 1 }';
  StringChangeEx(Command, '"', '\"', True);
  Result := Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "' + Command + '"', '', SW_HIDE,
    ewWaitUntilTerminated, ExitCode) and (ExitCode = 0);
end;

// A non-empty result stops the installation and is shown to the user.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExitCode: Integer;
begin
  Result := '';
  if Pos(Lowercase(ExpandConstant('{localappdata}\Ferrium\')),
    Lowercase(AddBackslash(ExpandFileName(ExpandConstant('{app}'))))) = 1 then
  begin
    Result := CustomMessage('ProfileFolder');
    Exit;
  end;
  if WebView2Installed then
    Exit;
  WizardForm.PreparingLabel.Caption := CustomMessage('InstallingWebView2');
  WizardForm.PreparingLabel.Visible := True;
  try
    DownloadTemporaryFile(WebView2Url, WebView2Setup, '', nil);
    if IsFromMicrosoft(ExpandConstant('{tmp}\' + WebView2Setup)) then
      Exec(ExpandConstant('{tmp}\' + WebView2Setup), '/silent /install', '', SW_SHOW,
        ewWaitUntilTerminated, ExitCode)
    else
      Log('The WebView2 setup does not have the signature of Microsoft.');
  except
    Log(GetExceptionMessage);
  end;
  if not WebView2Installed then
    Result := CustomMessage('WebView2Failed');
end;

// Windows does not let anyone write to a program that is running.
function FerriumRunning: Boolean;
var
  Exe: String;
begin
  Result := False;
  Exe := ExpandConstant('{app}\ferrium.exe');
  if FileExists(Exe) then
    try
      TFileStream.Create(Exe, fmOpenReadWrite).Free;
    except
      Result := True;
    end;
end;

// Updates close Ferrium, but the uninstaller cannot, and would leave the program behind.
function InitializeUninstall: Boolean;
begin
  Result := True;
  while Result and FerriumRunning do
    Result := SuppressibleMsgBox(CustomMessage('CloseFerrium'), mbError, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
end;
