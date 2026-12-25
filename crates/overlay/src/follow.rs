//! Busca la ventana del juego y su monitor. Solo pregunta a Windows; no toca el proceso.

use crate::{
    model::{App, Options},
    place::{Place, Rect, Scene, Screen, choose},
};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};
use windows::core::BOOL;

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

fn pid_of(w: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: si la ventana ya no existe, `pid` queda a cero.
    unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
    pid
}

pub fn is_front(pid: u32) -> bool {
    // SAFETY: sin argumentos.
    pid_of(unsafe { GetForegroundWindow() }) == pid
}

struct Search {
    pid: u32,
    best: Option<(i64, HWND)>,
}

unsafe extern "system" fn visit(w: HWND, p: LPARAM) -> BOOL {
    // SAFETY: `p` es la búsqueda de `window_of`, viva durante la enumeración.
    let s = unsafe { &mut *(p.0 as *mut Search) };
    // SAFETY: consultas sobre una ventana que puede haber desaparecido; fallan sin daño.
    if pid_of(w) == s.pid && unsafe { IsWindowVisible(w) }.as_bool() {
        let mut r = RECT::default();
        // SAFETY: estructura local.
        let _ = unsafe { GetWindowRect(w, &mut r) };
        let (x, y) = Rect::from(r).size();
        let area = x as i64 * y as i64;
        if area > 0 && s.best.is_none_or(|b| area > b.0) {
            s.best = Some((area, w));
        }
    }
    true.into()
}

/// La que está en uso o, si no, la mayor del proceso.
fn window_of(pid: u32) -> Option<HWND> {
    // SAFETY: sin argumentos.
    let front = unsafe { GetForegroundWindow() };
    if !front.is_invalid() && pid_of(front) == pid {
        return Some(front);
    }
    let mut s = Search { pid, best: None };
    // SAFETY: la función se ejecuta antes de volver, con `s` viva.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut s as isize)) };
    s.best.map(|b| b.1)
}

/// `None` si se acaba de desconectar.
fn describe(handle: HMONITOR) -> Option<Screen> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut x, mut y) = (96, 96);
    // SAFETY: estructuras locales con su tamaño declarado.
    unsafe {
        if !GetMonitorInfoW(handle, &mut i).as_bool() {
            return None;
        }
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    Some(Screen { full: i.rcMonitor.into(), work: i.rcWork.into(), dpi: x })
}

unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, p: LPARAM) -> BOOL {
    // SAFETY: `p` es la lista de `other_than`, viva durante la enumeración.
    unsafe { &mut *(p.0 as *mut Vec<HMONITOR>) }.push(m);
    true.into()
}

fn other_than(m: HMONITOR) -> Option<Screen> {
    let mut all: Vec<HMONITOR> = vec![];
    // SAFETY: la función se ejecuta antes de volver, con `all` viva.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut all as isize)) };
    all.into_iter().filter(|x| *x != m).find_map(describe)
}

fn client_area(w: HWND) -> Option<Rect> {
    let (mut r, mut p) = (RECT::default(), POINT::default());
    // SAFETY: estructuras locales.
    unsafe {
        GetClientRect(w, &mut r).ok()?;
        ClientToScreen(w, &mut p).ok().ok()?;
    }
    Some(Rect { left: p.x, top: p.y, right: p.x + r.right, bottom: p.y + r.bottom })
}

/// ¿Hay otra ventana normal sobre ese punto? Las que siempre están encima son otros overlays o
/// avisos: no significan que se haya dejado de ver el juego.
fn covered(pid: u32, at: (i32, i32)) -> bool {
    // SAFETY: consultas sin punteros; nuestra ventana es transparente al ratón y no cuenta.
    unsafe {
        let w = GetAncestor(WindowFromPoint(POINT { x: at.0, y: at.1 }), GA_ROOT);
        !w.is_invalid() && pid_of(w) != pid && GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0
    }
}

/// `size`: tamaño del overlay, si ya se conoce. `leave`: usar otro monitor si lo hay.
pub fn find(app: Option<&App>, size: Option<(i32, i32)>, o: &Options, leave: bool) -> Option<Place> {
    let window = app.and_then(|a| window_of(a.pid));
    // SAFETY: con una ventana nula o destruida devuelve el monitor principal.
    let m = unsafe { MonitorFromWindow(window.unwrap_or_default(), MONITOR_DEFAULTTOPRIMARY) };
    // SAFETY: consulta sin punteros.
    let minimized = window.is_some_and(|w| unsafe { IsIconic(w) }.as_bool());
    let scene = Scene {
        screen: describe(m)?,
        other: leave.then(|| other_than(m)).flatten(),
        window: window.is_some(),
        client: window.filter(|_| !minimized).and_then(client_area),
        minimized,
        game: app.is_some_and(|a| a.game.is_some()),
        foreground: app.is_some_and(|a| a.foreground),
    };
    Some(choose(&scene, size, o, |at| app.is_some_and(|a| covered(a.pid, at))))
}
