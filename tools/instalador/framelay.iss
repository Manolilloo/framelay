; Instalador de Framelay. No se compila a mano: lo hace tools\publicar.ps1, que le pasa la versión.
; Instala solo para el usuario actual, sin administrador, y no toca nada más de Windows.
#ifndef Version
  #error Falta la version. Usa tools\publicar.ps1
#endif
#define Raiz "..\.."
#define Origen Raiz + "\target\portable\Framelay"

[Setup]
; No cambiar nunca el AppId: es como se reconoce una versión anterior para actualizarla.
AppId={{7E0B6C1A-3F52-4D0E-9C77-F1A3E1A70A25}
AppName=Framelay
AppVersion={#Version}
AppVerName=Framelay {#Version}
AppPublisher=Manolilloo
AppPublisherURL=https://github.com/Manolilloo/framelay
AppSupportURL=https://github.com/Manolilloo/framelay/issues
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Framelay
DisableProgramGroupPage=yes
; Dos pantallas: instalar y abrir. Para elegir otra carpeta: Framelay-Setup.exe /DIR="C:\ruta"
DisableDirPage=yes
DisableReadyPage=yes
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile={#Raiz}\crates\app\icono.ico
UninstallDisplayIcon={app}\Framelay.exe
UninstallDisplayName=Framelay
WizardStyle=modern dynamic
WizardImageFile=lateral.png
WizardImageFileDynamicDark=lateral.png
WizardSmallImageFile=pequena.png
WizardSmallImageFileDynamicDark=pequena.png
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Raiz}\target\publicar
OutputBaseFilename=Framelay-Setup

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Messages]
WizardSelectTasks=Instalar Framelay
SelectTasksDesc=Solo para tu usuario y sin permisos de administrador.
SelectTasksLabel2=Se instala en unos segundos. Podrás abrirlo desde el menú Inicio.
FinishedHeadingLabel=Framelay está instalado
FinishedLabel=Para ver el overlay mientras juegas, pon el juego en «ventana sin bordes».
ClickFinish=Si cierras la ventana, Framelay sigue junto al reloj.

[Tasks]
Name: "escritorio"; Description: "Crear un icono en el escritorio"; Flags: unchecked

[Files]
Source: "{#Origen}\Framelay.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Origen}\framelay-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Origen}\framelay-overlay.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Origen}\PresentMon-*.exe"; DestDir: "{app}"; Flags: ignoreversion
; El lector de temperatura solo se activa si el usuario lo pide.
Source: "{#Origen}\sensors\*"; DestDir: "{app}\sensors"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#Origen}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Origen}\LICENCIAS-DE-TERCEROS.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Framelay"; Filename: "{app}\Framelay.exe"
Name: "{autodesktop}\Framelay"; Filename: "{app}\Framelay.exe"; Tasks: escritorio

[Run]
Filename: "{app}\Framelay.exe"; Description: "Abrir Framelay"; Flags: nowait postinstall skipifsilent

[Code]
const
  WM_CLOSE = $0010;

{ Cierra una ventana de Framelay por su clase y espera a que desaparezca. }
procedure CerrarVentana(const Clase: String);
var
  I: Integer;
begin
  for I := 1 to 30 do
  begin
    if FindWindowByClassName(Clase) = 0 then
      Exit;
    if I = 1 then
      PostMessage(FindWindowByClassName(Clase), WM_CLOSE, 0, 0);
    Sleep(100);
  end;
end;

{ Un programa abierto no deja escribir en su archivo. }
function EnUso(const Archivo: String): Boolean;
var
  F: TFileStream;
begin
  Result := False;
  if not FileExists(Archivo) then
    Exit;
  try
    F := TFileStream.Create(Archivo, fmOpenReadWrite or fmShareExclusive);
    F.Free;
  except
    Result := True;
  end;
end;

{ Lo mismo que «Cerrar todo»: primero el motor, que cierra el overlay, y después la ventana y el icono. }
function CerrarFramelay(const Carpeta: String): Boolean;
var
  Codigo, I: Integer;
begin
  Result := True;
  if not FileExists(Carpeta + '\framelay-cli.exe') then
    Exit;
  Exec(Carpeta + '\framelay-cli.exe', 'api quit', '', SW_HIDE, ewWaitUntilTerminated, Codigo);
  CerrarVentana('framelay-ventana');
  CerrarVentana('framelay-bandeja');
  for I := 1 to 50 do
  begin
    Result := not (EnUso(Carpeta + '\framelay-cli.exe') or EnUso(Carpeta + '\framelay-overlay.exe') or EnUso(Carpeta + '\Framelay.exe'));
    if Result then
      Exit;
    Sleep(100);
  end;
end;

procedure CurPageChanged(Pagina: Integer);
begin
  if Pagina = wpSelectTasks then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not CerrarFramelay(ExpandConstant('{app}')) then
    Result := 'Framelay sigue abierto. Ciérralo con «Cerrar todo», en el icono junto al reloj, y vuelve a intentarlo.';
end;

{ El lector de temperatura está en «Archivos de programa»: quitarlo necesita permiso. }
procedure CurUninstallStepChanged(Paso: TUninstallStep);
var
  Codigo: Integer;
begin
  if (Paso = usUninstall) and not UninstallSilent and DirExists(ExpandConstant('{commonpf64}\Framelay\sensors')) then
    if MsgBox('¿Quitar también el lector de temperatura del procesador? Windows pedirá permiso. El driver PawnIO se queda: puede usarlo otro programa, y se quita desde Aplicaciones instaladas.', mbConfirmation, MB_YESNO) = IDYES then
      Exec(ExpandConstant('{app}\framelay-cli.exe'), 'setup sensors off', '', SW_HIDE, ewWaitUntilTerminated, Codigo);
end;

function InitializeUninstall(): Boolean;
begin
  Result := CerrarFramelay(ExpandConstant('{app}'));
  if not Result then
    SuppressibleMsgBox('Framelay sigue abierto. Ciérralo con «Cerrar todo», en el icono junto al reloj, y vuelve a intentarlo.', mbError, MB_OK, IDOK);
end;
