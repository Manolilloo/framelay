//! Ventana sin bordes, siempre encima, que ni recibe el ratón ni roba el foco.

use std::sync::Once;
use windows::{
    Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*},
    core::{Result, w},
};

/// Lo recibe el hilo cuando cambian los monitores, la resolución o la escala.
pub const WM_SCREEN: u32 = WM_APP + 1;

pub struct Window(pub HWND);

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // Solo se cierra desde nuestro código.
        WM_CLOSE => LRESULT(0),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            // SAFETY: aviso al propio hilo, sin punteros.
            let _ = unsafe { PostMessageW(None, WM_SCREEN, WPARAM(0), LPARAM(0)) };
            LRESULT(0)
        }
        // SAFETY: argumentos recibidos de Windows.
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

impl Window {
    pub fn new(extra: WINDOW_EX_STYLE) -> Result<Self> {
        static CLASS: Once = Once::new();
        let name = w!("hw-overlay");
        // SAFETY: clase con nombre constante; el procedimiento vive tanto como el programa.
        unsafe {
            let module = GetModuleHandleW(None)?.into();
            CLASS.call_once(|| {
                let c = WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: module,
                    lpszClassName: name,
                    ..Default::default()
                };
                RegisterClassW(&c);
            });
            let style = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | extra;
            Ok(Self(CreateWindowExW(style, name, name, WS_POPUP, 0, 0, 1, 1, None, None, Some(module), None)?))
        }
    }

    pub fn place(&self, at: (i32, i32), size: (i32, i32)) -> Result<()> {
        // SAFETY: ventana propia.
        unsafe { SetWindowPos(self.0, None, at.0, at.1, size.0, size.1, SWP_NOACTIVATE | SWP_NOZORDER) }
    }

    pub fn show(&self, yes: bool) {
        // SAFETY: ventana propia; mostrarla así no cambia el foco.
        unsafe {
            let _ = ShowWindow(self.0, if yes { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    /// Vuelve a ponerla la primera entre las que siempre están encima.
    pub fn raise(&self) {
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER;
        // SAFETY: ventana propia.
        let _ = unsafe { SetWindowPos(self.0, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
    }

    /// ¿Tiene encima una ventana visible de ese proceso?
    pub fn is_below(&self, pid: u32) -> bool {
        let mut h = self.0;
        // SAFETY: recorre ventanas que pueden desaparecer; entonces termina.
        unsafe {
            while let Ok(up) = GetWindow(h, GW_HWNDPREV) {
                let mut p = 0;
                GetWindowThreadProcessId(up, Some(&mut p));
                if p == pid && IsWindowVisible(up).as_bool() {
                    return true;
                }
                h = up;
            }
        }
        false
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: ventana propia, destruida en el hilo que la creó.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}
