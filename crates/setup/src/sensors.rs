//! Temperatura del procesador: instala el driver PawnIO y el auxiliar que lo lee.
//!
//! El auxiliar vive en «Archivos de programa», donde solo escribe un administrador, y lo abre una
//! tarea de Windows cuando el motor lo necesita. Así el permiso se pide una vez y no en cada arranque.

use crate::{crypto::file_is, folder, net, run, tool, wide};
use std::{
    fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::{System::Registry::*, UI::Shell::FOLDERID_ProgramFiles};

const EXE: &str = "framelay-sensors.exe";
const TASK: &str = r"\Framelay\Sensores";
/// Versión comprobada del driver. Se descarga de su autor: su licencia y su instalador son suyos.
const DRIVER: (&str, u64, &str) = (
    "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe",
    3_410_960,
    "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032",
);

fn home() -> PathBuf {
    folder(&FOLDERID_ProgramFiles).join("Framelay")
}

/// Dónde queda el auxiliar instalado.
pub fn helper() -> PathBuf {
    home().join("sensors").join(EXE)
}

/// La misma señal que usa LibreHardwareMonitor: su entrada en la lista de programas instalados.
fn driver_installed() -> bool {
    let name = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO");
    [KEY_WOW64_64KEY, KEY_WOW64_32KEY].into_iter().any(|view| {
        let mut k = std::ptr::null_mut();
        // SAFETY: cadena terminada en nulo; la clave se cierra si se ha abierto.
        unsafe {
            let ok = RegOpenKeyExW(HKEY_LOCAL_MACHINE, name.as_ptr(), 0, KEY_QUERY_VALUE | view, &mut k) == 0;
            if ok {
                RegCloseKey(k);
            }
            ok
        }
    })
}

pub fn installed() -> bool {
    helper().is_file() && driver_installed()
}

/// Pide a Windows que abra el auxiliar. No espera, y no pide permiso: la tarea ya lo tiene.
pub fn wake() -> bool {
    if !installed() {
        return false;
    }
    let mut c = tool("schtasks.exe");
    c.args(["/run", "/tn", TASK]).stdout(Stdio::null()).stderr(Stdio::null());
    c.status().is_ok_and(|s| s.success())
}

fn powershell(script: &str) -> Command {
    let mut c = tool(r"WindowsPowerShell\v1.0\powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    c
}

fn install_driver(at: &Path) -> Result<(), String> {
    // Si algo saliera mal con el driver, se puede volver atrás. Puede estar desactivado en el equipo:
    // no impide seguir.
    let _ = run(powershell(
        "Checkpoint-Computer -Description 'Antes de PawnIO (Framelay)' -RestorePointType DEVICE_DRIVER_INSTALL",
    ));
    let (url, size, hash) = DRIVER;
    let data = net::get(url, size).map_err(|e| format!("no se ha podido descargar PawnIO: {e}"))?;
    let file = at.join("PawnIO_setup.exe");
    fs::write(&file, data).map_err(|e| e.to_string())?;
    // Abierto sin dejar escribir: lo que se comprueba es lo que se ejecuta.
    const SHARE_READ: u32 = 1;
    let held = fs::File::options().read(true).share_mode(SHARE_READ).open(&file).map_err(|e| e.to_string())?;
    let r = if file_is(&held, size, hash) {
        let mut c = Command::new(&file);
        c.args(["-install", "-silent"]).stdin(Stdio::null());
        c.status().map_err(|e| e.to_string())
    } else {
        Err("PawnIO no coincide con la versión comprobada; no se ejecuta".into())
    };
    drop(held);
    let _ = fs::remove_file(&file);
    const NEEDS_RESTART: i32 = 3010;
    match r?.code() {
        Some(0) if driver_installed() => Ok(()),
        Some(NEEDS_RESTART) => {
            Err("reinicia el equipo para acabar de instalar PawnIO y vuelve a pulsar «Activar»".into())
        }
        c => Err(format!("el instalador de PawnIO ha fallado (código {})", c.unwrap_or(-1))),
    }
}

/// Lo que ejecuta la tarea y quién puede pedirlo: los usuarios de este equipo, pero no cambiarla.
fn task(exe: &Path) -> String {
    let exe = exe.display().to_string().replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Lee la temperatura del procesador para Framelay. Solo lee, y se cierra tras un minuto sin uso.</Description></RegistrationInfo>
  <Principals><Principal id="Author"><UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author"><Exec><Command>"{exe}"</Command></Exec></Actions>
</Task>"#
    )
}

fn stop() {
    let mut c = tool("schtasks.exe");
    c.args(["/end", "/tn", TASK]).stdout(Stdio::null()).stderr(Stdio::null());
    let _ = c.status();
    // Hasta que se cierra, Windows no deja cambiar sus archivos.
    std::thread::sleep(std::time::Duration::from_millis(700));
}

/// Necesita permisos de administrador. `bundled`: el auxiliar que viene con el programa.
pub fn install(bundled: &Path) -> Result<(), String> {
    let home = home();
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let r = place(bundled, &home);
    // Quien lo ha pedido no puede leer lo que se imprime aquí.
    let _ = fs::write(home.join("resultado.txt"), r.as_ref().err().map_or("", |e| e));
    r
}

/// Por qué falló la última instalación. La hace otro proceso, que no puede contestar.
pub fn outcome() -> Option<String> {
    fs::read_to_string(home().join("resultado.txt")).ok().filter(|t| !t.trim().is_empty())
}

fn place(bundled: &Path, home: &Path) -> Result<(), String> {
    if !bundled.join(EXE).is_file() {
        return Err("falta el auxiliar de sensores junto al programa".into());
    }
    if !driver_installed() {
        install_driver(home)?;
    }
    stop();
    let to = home.join("sensors");
    let io = |e: std::io::Error| format!("no se ha podido copiar el auxiliar: {e}");
    if to.exists() {
        fs::remove_dir_all(&to).map_err(io)?;
    }
    fs::create_dir_all(&to).map_err(io)?;
    for f in fs::read_dir(bundled).map_err(io)? {
        let f = f.map_err(io)?;
        if f.path().is_file() {
            fs::copy(f.path(), to.join(f.file_name())).map_err(io)?;
        }
    }
    let xml = home.join("tarea.xml");
    let text: Vec<u8> =
        std::iter::once(0xFEFF).chain(task(&to.join(EXE)).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    fs::write(&xml, text).map_err(io)?;
    // Por COM y no con schtasks: solo así se dice quién puede ponerla en marcha.
    let file = xml.display().to_string().replace('\'', "''");
    let r = run(powershell(&format!(
        "$ErrorActionPreference = 'Stop'; $s = New-Object -ComObject Schedule.Service; $s.Connect(); \
         $r = $s.GetFolder('\\'); try {{ $f = $r.GetFolder('Framelay') }} catch {{ $f = $r.CreateFolder('Framelay') }}; \
         $x = [IO.File]::ReadAllText('{file}'); \
         $null = $f.RegisterTask('Sensores', $x, 6, 'SYSTEM', $null, 5, 'D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;IU)')"
    )));
    let _ = fs::remove_file(&xml);
    r.map_err(|e| format!("no se ha podido crear la tarea de Windows: {e}"))
}

/// Quita el auxiliar y su tarea. PawnIO se queda: puede usarlo otro programa.
pub fn remove() -> Result<(), String> {
    stop();
    let mut c = tool("schtasks.exe");
    c.args(["/delete", "/f", "/tn", TASK]);
    let task = run(c);
    let home = home();
    if home.exists() {
        fs::remove_dir_all(&home).map_err(|e| e.to_string())?;
    }
    task
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_permission_nothing_changes() {
        assert!(helper().is_absolute() && helper().ends_with(r"Framelay\sensors\framelay-sensors.exe"));
        let t = task(Path::new(r"C:\Archivos & más\x.exe"));
        assert!(t.contains(r#"<Command>"C:\Archivos &amp; más\x.exe"</Command>"#) && t.contains("S-1-5-18"));
        assert!(
            DRIVER.0.starts_with("https://github.com/namazso/PawnIO.Setup/releases/download/") && DRIVER.2.len() == 64
        );
    }
}
