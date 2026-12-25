//! Icono junto al reloj. Es un proceso mínimo: la ventana entera ya se ha cerrado y no ocupa memoria.

use crate::{link, open_self};
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, Result, w},
};

pub const CLASS: PCWSTR = w!("hw-overlay-bandeja");
const WM_ICON: u32 = WM_APP;
const OPEN: usize = 1;
const TOGGLE: usize = 2;
const QUIT: usize = 3;

fn icon(h: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_ICON,
        ..Default::default()
    };
    let tip = "HW Overlay".encode_utf16();
    d.szTip.iter_mut().zip(tip).for_each(|(to, c)| *to = c);
    // SAFETY: el icono es un recurso de este programa.
    unsafe {
        if let Ok(m) = GetModuleHandleW(None) {
            // El tamaño justo: reducir el grande lo dejaría borroso.
            let side = GetSystemMetrics(SM_CXSMICON);
            let i = LoadImageW(Some(m.into()), PCWSTR(1 as _), IMAGE_ICON, side, side, LR_SHARED);
            d.hIcon = HICON(i.unwrap_or_default().0);
        }
    }
    d
}

fn add(h: HWND) {
    // SAFETY: estructura completa y ventana propia.
    let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &icon(h)) };
}

fn menu(h: HWND) {
    // SAFETY: menú propio, destruido al terminar.
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, OPEN, w!("Abrir"));
        let _ = AppendMenuW(m, MF_STRING, TOGGLE, w!("Mostrar u ocultar el overlay"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, QUIT, w!("Cerrar todo"));
        let _ = SetMenuDefaultItem(m, OPEN as u32, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Sin esto el menú no se cerraría al pulsar fuera.
        let _ = SetForegroundWindow(h);
        let picked = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
        choose(h, picked.0 as usize);
    }
}

fn choose(h: HWND, what: usize) {
    match what {
        // La ventana nueva cierra este icono en cuanto está lista.
        OPEN => drop(open_self(&[])),
        TOGGLE => drop(link::once("toggle_overlay")),
        QUIT => {
            let _ = link::once("quit");
            // SAFETY: ventana propia.
            let _ = unsafe { DestroyWindow(h) };
        }
        _ => {}
    }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ICON => match l.0 as u32 {
            WM_LBUTTONUP => choose(h, OPEN),
            WM_RBUTTONUP => menu(h),
            _ => {}
        },
        // Para las pruebas, que no pueden pulsar el menú.
        WM_COMMAND => choose(h, w.0),
        WM_DESTROY => {
            // SAFETY: retira el icono propio y termina el bucle.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &icon(h));
                PostQuitMessage(0);
            }
        }
        // El explorador se ha reiniciado y ha perdido los iconos.
        // SAFETY: nombre constante.
        m if m == unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) } => add(h),
        // SAFETY: argumentos recibidos de Windows.
        _ => return unsafe { DefWindowProcW(h, m, w, l) },
    }
    LRESULT(0)
}

pub fn run() -> Result<()> {
    // SAFETY: ventana oculta propia; no puede ser de solo mensajes o no recibiría «TaskbarCreated».
    unsafe {
        if FindWindowW(CLASS, None).is_ok() {
            return Ok(());
        }
        let module = GetModuleHandleW(None)?.into();
        let c =
            WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module, lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&c);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("HW Overlay"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module),
            None,
        )?;
        add(h);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
    Ok(())
}
