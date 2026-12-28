; Instalador de Calco, solo para el usuario y sin permisos de administrador.
; Se compila con Inno Setup 7, después de `cargo build --release --workspace`:
;   python instalador\licencias.py target\LICENCIAS-DE-TERCEROS.txt
;   ISCC.exe instalador\calco.iss

#define Exe "..\target\release\calco.exe"
#define Version GetVersionNumbersString(Exe)
#define Version Copy(Version, 1, RPos(".", Version) - 1)

[Setup]
AppId={{6C1B7B0E-5B0B-4B52-9C61-CA1C0CA1C001}
AppName=Calco
AppVersion={#Version}
AppVerName=Calco {#Version}
AppPublisher=K31NER
AppPublisherURL=https://github.com/K31NER/calco
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Calco
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
OutputDir=..\target
OutputBaseFilename=Calco-{#Version}-instalador
SetupIconFile=..\assets\icono.ico
UninstallDisplayIcon={app}\calco.exe
WizardStyle=modern dynamic
Compression=lzma2/max
SolidCompression=yes
; De cerrar Calco se encarga él mismo: ver PrepareToInstall.
CloseApplications=no

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "escritorio"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\calco-ia.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENCIA.txt"; Flags: ignoreversion
Source: "..\crates\tinyasr\LICENSE"; DestDir: "{app}"; DestName: "LICENCIA-GPL-3.0.txt"; Flags: ignoreversion
Source: "..\target\LICENCIAS-DE-TERCEROS.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Calco"; Filename: "{app}\calco.exe"
Name: "{autodesktop}\Calco"; Filename: "{app}\calco.exe"; Tasks: escritorio

[Registry]
; La escribe Calco al abrirse; al desinstalar se quita.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Calco"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\calco.exe"; Flags: nowait

[UninstallRun]
Filename: "{app}\calco.exe"; Parameters: "--cerrar"; RunOnceId: "cerrar"; Flags: waituntilterminated

[UninstallDelete]
; Los modelos se vuelven a descargar si hacen falta.
Type: filesandordirs; Name: "{localappdata}\Calco\modelos"
Type: dirifempty; Name: "{localappdata}\Calco"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  R: Integer;
begin
  { Con el programa nuevo, por si el que está abierto es de otra carpeta. }
  ExtractTemporaryFile('calco.exe');
  Exec(ExpandConstant('{tmp}\calco.exe'), '--cerrar', '', SW_HIDE, ewWaitUntilTerminated, R);
  Result := '';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
    if DirExists(ExpandConstant('{userappdata}\Calco')) then
      if MsgBox('¿Borrar también tu historial, tus carpetas guardadas y tus ajustes? No se puede deshacer.',
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(ExpandConstant('{userappdata}\Calco'), True, True, True);
end;
