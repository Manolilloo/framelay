//! Lo que cambia algo fuera del programa, y nada más: el permiso para medir FPS, el lector de
//! temperaturas y las actualizaciones. Es el único paquete que pide permisos o usa Internet.

mod crypto;
mod elevate;
mod net;
mod permit;
mod sensors;
mod sid;
mod update;

pub use elevate::elevated;
pub use net::tell;
pub use permit::{Fps, fps, grant_fps};
pub use sensors::{
    helper as sensors_helper, install as install_sensors, installed as sensors_installed, outcome as sensors_outcome,
    remove as remove_sensors, wake as wake_sensors,
};
pub use sid::my_sid;
pub use update::{Order, Phase, SOURCE, Status, Updater, apply, window_open};

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Las carpetas se preguntan a Windows: las variables del entorno las puede cambiar cualquier
/// programa del usuario, y de ellas dependería lo que se abre con permisos de administrador.
fn folder(id: &windows_sys::core::GUID) -> PathBuf {
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::SHGetKnownFolderPath};
    let mut p = std::ptr::null_mut();
    // SAFETY: la cadena la reserva Windows, termina en nulo y se copia antes de liberarla.
    unsafe {
        let r = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p);
        let len = if r == 0 { (0..).take_while(|i| *p.add(*i) != 0).count() } else { 0 };
        let s = if len > 0 { String::from_utf16_lossy(std::slice::from_raw_parts(p, len)) } else { String::new() };
        CoTaskMemFree(p.cast());
        s.into()
    }
}

/// Un programa de Windows, sin ventana y sin las variables del usuario.
fn tool(name: &str) -> Command {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_System, FOLDERID_Windows,
    };
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = folder(&FOLDERID_System);
    let mut c = Command::new(system.join(name));
    let windows = folder(&FOLDERID_Windows);
    c.env_clear().env("SystemRoot", &windows).env("windir", &windows).env("PATH", &system);
    c.env("ProgramFiles", folder(&FOLDERID_ProgramFiles)).env("ProgramData", folder(&FOLDERID_ProgramData));
    c.stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    c
}

/// Lo ejecuta y espera. Con fallo, lo que haya dicho.
fn run(mut c: Command) -> Result<(), String> {
    let o = c.output().map_err(|e| e.to_string())?;
    if o.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(if o.stderr.is_empty() { &o.stdout } else { &o.stderr }).trim().to_owned();
    Err(format!("código {}: {}", o.status.code().unwrap_or(-1), said.chars().take(300).collect::<String>()))
}
