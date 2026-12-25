//! Vuelve a abrir este mismo programa con el aviso de administrador de Windows, y espera.

use crate::wide;
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0},
    System::Threading::{GetExitCodeProcess, WaitForSingleObject},
    UI::{
        Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_HIDE,
    },
};

/// Lo más que puede tardar: descargar e instalar el driver con una conexión lenta.
const LIMIT_MS: u32 = 10 * 60_000;

/// `args` no puede llevar comillas ni espacios: son órdenes propias. `window`: la que lo pide, para
/// que el aviso salga delante. Devuelve el código de salida.
pub fn elevated(args: &[&str], window: isize) -> Result<u32, String> {
    if args.iter().any(|a| a.is_empty() || a.contains(['"', ' ', '\\'])) {
        return Err("orden no válida".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (verb, file, line) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&args.join(" ")));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: window as _,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: line.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: cadenas vivas durante la llamada; el identificador del proceso se cierra al acabar.
    unsafe {
        if ShellExecuteExW(&mut i) == 0 {
            return Err(match GetLastError() {
                ERROR_CANCELLED => "Has dicho que no al permiso. No se ha cambiado nada".into(),
                e => std::io::Error::from_raw_os_error(e as i32).to_string(),
            });
        }
        if i.hProcess.is_null() {
            return Err("Windows no ha abierto el programa".into());
        }
        let mut code = 1;
        let done = WaitForSingleObject(i.hProcess, LIMIT_MS) == WAIT_OBJECT_0;
        GetExitCodeProcess(i.hProcess, &mut code);
        CloseHandle(i.hProcess);
        if done { Ok(code) } else { Err("está tardando demasiado".into()) }
    }
}
