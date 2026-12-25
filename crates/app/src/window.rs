//! Ventana de Windows: mensajes, ratón, teclado y cuándo hay que dibujar.

use crate::{
    app::{App, Ask},
    canvas::Canvas,
    chord::{self, Pressed},
    data::SPAN,
    link::{Engine, Link},
    open_self, tray,
    ui::*,
};
use std::{cell::RefCell, path::PathBuf, time::Duration};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};

const CLASS: PCWSTR = w!("hw-overlay-ventana");
const WM_NEWS: u32 = WM_APP;
/// Avance de la gráfica: a 25 por segundo cada paso es de un píxel.
const SMOOTH: usize = 1;
const SMOOTH_MS: u32 = 40;
const TOAST: usize = 2;
const UNSEEN: usize = 3;
const UNSEEN_MS: u32 = 500;
const SMALLEST: (f32, f32) = (1000.0, 700.0);
const NORMAL: (f32, f32) = (1280.0, 860.0);

pub struct Options {
    pub software: bool,
    /// Abrir el motor también en una prueba.
    pub launch: bool,
    /// Número de monitor en el que probarla.
    pub test: Option<usize>,
}

struct Window {
    h: HWND,
    app: App,
    canvas: Canvas,
    dpi: f32,
    mouse: Option<(f32, f32)>,
    hover: Option<Act>,
    down: Option<Act>,
    focus: Option<Act>,
    /// El foco solo se enseña si se ha usado el teclado.
    keyboard: bool,
    smooth: bool,
    test: bool,
    /// Se cierra también el motor: no debe quedar el icono.
    leaving: bool,
}

thread_local! {
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
}

/// Acceso al estado. Un diálogo de Windows puede volver a llamar aquí mientras está abierto: se ignora.
fn with<T>(f: impl FnOnce(&mut Window) -> T) -> Option<T> {
    WINDOW.with(|w| w.try_borrow_mut().ok()?.as_mut().map(f))
}

fn point(l: LPARAM, dpi: f32) -> (f32, f32) {
    let k = 96.0 / dpi;
    ((l.0 & 0xFFFF) as i16 as f32 * k, (l.0 >> 16 & 0xFFFF) as i16 as f32 * k)
}

impl Window {
    fn redraw(&self) {
        // SAFETY: ventana propia.
        let _ = unsafe { InvalidateRect(Some(self.h), None, false) };
    }

    fn paint(&mut self) {
        let (app, dpi) = (&mut self.app, self.dpi);
        let r = self.canvas.frame(dpi, |c, size| {
            let mut ui = Ui {
                c,
                hits: Vec::with_capacity(64),
                hover: self.hover.clone(),
                down: self.down.clone(),
                focus: self.focus.clone().filter(|_| self.keyboard),
            };
            app.draw(&mut ui, size);
            app.hits = ui.hits;
        });
        if r.is_err() {
            // Se ha perdido la gráfica: la siguiente pasada lo rehace todo.
            self.app.scenery.release();
            self.redraw();
        }
        if matches!(r, Ok(false)) {
            // Al volver no avisa nadie: se prueba con calma hasta que se vea.
            // SAFETY: temporizador de la ventana propia.
            unsafe { SetTimer(Some(self.h), UNSEEN, UNSEEN_MS, None) };
        }
        // Lo que hay bajo el ratón puede haber cambiado sin que se mueva.
        self.aim();
        self.pace();
    }

    /// Solo se anima si se está usando la ventana. En segundo plano basta con cada dato nuevo.
    fn pace(&mut self) {
        // SAFETY: consulta sin efectos.
        let front = unsafe { GetForegroundWindow() } == self.h || self.test;
        let a = &self.app;
        let on = front && !a.hidden && a.page == Page::Home && a.back.is_none() && a.engine == Engine::On;
        if on != self.smooth {
            self.smooth = on;
            // SAFETY: temporizador de la ventana propia.
            unsafe {
                if on {
                    SetTimer(Some(self.h), SMOOTH, SMOOTH_MS, None);
                } else {
                    let _ = KillTimer(Some(self.h), SMOOTH);
                }
            }
        }
    }

    fn under(&self) -> Option<Act> {
        let p = self.mouse?;
        self.app.hits.iter().rev().find(|h| h.has(p)).map(|h| h.act.clone())
    }

    /// Actualiza qué hay bajo el ratón.
    fn aim(&mut self) {
        let hover = self.under();
        if hover != self.hover {
            self.hover = hover;
            self.redraw();
        }
        if self.app.page == Page::Home && self.down.is_none() {
            let x = self.mouse.filter(|_| self.hover == Some(Act::Timeline)).map(|m| m.0);
            // Con el teclado se sigue mirando el mismo instante aunque el ratón esté fuera.
            if (x.is_some() || !self.keyboard) && self.app.look_at(x) {
                self.redraw();
            }
        }
    }

    fn moved(&mut self, p: (f32, f32)) {
        if self.mouse.is_none() && !self.test {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.h,
                dwHoverTime: 0,
            };
            // SAFETY: estructura local completa.
            let _ = unsafe { TrackMouseEvent(&mut t) };
        }
        self.mouse = Some(p);
        match self.down {
            Some(Act::Slide(s)) => self.slide(s, p.0),
            Some(Act::Osd) => {
                self.app.drag(p);
                self.redraw();
            }
            _ => self.aim(),
        }
    }

    fn slide(&mut self, s: Slider, x: f32) {
        if let Some(h) = self.app.hits.iter().find(|h| h.act == Act::Slide(s)) {
            let v = (x - h.rect.x - 9.0) / (h.rect.w - 18.0);
            self.app.slide_to(s, v);
            self.redraw();
        }
    }

    fn press(&mut self, p: (f32, f32)) {
        self.mouse = Some(p);
        self.keyboard = false;
        self.aim();
        self.down = self.hover.clone();
        if self.down.is_none() && (self.app.confirm.take().is_some() | self.app.capture.take().is_some()) {
            self.redraw();
        }
        match self.down {
            Some(Act::Slide(s)) => self.slide(s, p.0),
            Some(Act::Osd) => self.app.grab(p),
            _ => {}
        }
        if self.down.is_some() {
            // SAFETY: ventana propia; se suelta al levantar el botón.
            unsafe { SetCapture(self.h) };
            self.redraw();
        }
    }

    fn release(&mut self, p: (f32, f32)) -> Ask {
        self.mouse = Some(p);
        let Some(a) = self.down.take() else { return Ask::Nothing };
        self.redraw();
        match a {
            Act::Slide(_) => self.app.slide_end(),
            Act::Osd => self.app.drop_osd(),
            a if self.under().as_ref() == Some(&a) => return self.app.act(a),
            _ => {}
        }
        Ask::Nothing
    }

    fn next_focus(&mut self, back: bool) {
        let n = self.app.hits.len();
        if n == 0 {
            return;
        }
        let now = self.focus.as_ref().and_then(|f| self.app.hits.iter().position(|h| h.act == *f));
        let i = match (now, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        let h = self.app.hits[i].clone();
        if let Some(c) = h.clip {
            // Si está fuera de la vista, la lista se mueve hasta él.
            let d = (h.rect.y - 16.0 - c.y).min(0.0) + (h.rect.bottom() + 16.0 - c.bottom()).max(0.0);
            self.app.scroll_by(d);
        }
        (self.focus, self.keyboard) = (Some(h.act), true);
        self.redraw();
    }

    /// Devuelve si la tecla era para la ventana.
    fn key(&mut self, k: u16) -> (bool, Ask) {
        // SAFETY: estado de las teclas según los mensajes ya recibidos por esta ventana.
        let held = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (ctrl, alt, shift) = (held(VK_CONTROL), held(VK_MENU), held(VK_SHIFT));
        if self.app.capture.is_some() {
            match chord::pressed(k, ctrl, alt, shift) {
                Pressed::Waiting => {}
                Pressed::Cancel => self.app.capture = None,
                Pressed::Clear => self.app.captured(None),
                Pressed::Chord(c) => self.app.captured(Some(c)),
                Pressed::Unknown => self.app.say("Esa tecla no se puede usar"),
            }
            self.redraw();
            return (true, Ask::Nothing);
        }
        if alt {
            return (false, Ask::Nothing);
        }
        let mut ask = Ask::Nothing;
        match (VIRTUAL_KEY(k), self.focus.clone().filter(|_| self.keyboard)) {
            (VK_TAB, _) if !ctrl => self.next_focus(shift),
            (VK_ESCAPE, _) => {
                (self.keyboard, self.app.confirm, self.app.back) = (false, None, None);
            }
            (VK_RETURN | VK_SPACE, Some(a)) => ask = self.app.act(a),
            (k @ (VK_LEFT | VK_RIGHT), Some(Act::Slide(s))) => {
                self.app.step(s, if k == VK_LEFT { -0.05 } else { 0.05 });
            }
            (k @ (VK_LEFT | VK_RIGHT), _) if self.app.page == Page::Home => {
                // Flechas: medio segundo atrás o adelante.
                let to = self.app.back.unwrap_or(0.0) + if k == VK_LEFT { 0.5 } else { -0.5 };
                self.app.back = (to > 0.0).then_some(to.min(SPAN));
                self.keyboard = true;
            }
            (VK_UP, _) => drop(self.app.scroll_by(-60.0)),
            (VK_DOWN, _) => drop(self.app.scroll_by(60.0)),
            (VK_PRIOR, _) => drop(self.app.scroll_by(-480.0)),
            (VK_NEXT, _) => drop(self.app.scroll_by(480.0)),
            (VK_1 | VK_2 | VK_3 | VK_4, _) if ctrl => {
                let p = [Page::Home, Page::Overlay, Page::Games, Page::Settings][(k - VK_1.0) as usize];
                ask = self.app.act(Act::Go(p));
            }
            _ => return (false, Ask::Nothing),
        }
        self.redraw();
        (true, ask)
    }

    fn news(&mut self) {
        self.app.receive();
        if self.leaving && self.app.engine != Engine::On {
            // SAFETY: ventana propia.
            let _ = unsafe { PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        if let Some(left) = self.app.toast_left() {
            // SAFETY: temporizador de la ventana propia.
            unsafe { SetTimer(Some(self.h), TOAST, left.max(Duration::from_millis(50)).as_millis() as u32, None) };
        }
        if !self.app.hidden {
            self.redraw();
        }
    }
}

/// Lo que abre un diálogo de Windows, ya sin el estado tomado.
fn attend(h: HWND, ask: Ask) {
    match ask {
        Ask::Nothing => {}
        Ask::Close => drop(with(|w| w.leaving = true)),
        Ask::ChooseGame => {
            if let Some(exe) = choose_game(h).and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())) {
                with(|w| {
                    w.app.create(&exe);
                    w.redraw();
                });
            }
        }
    }
}

fn picked(d: &IFileDialog, h: HWND, filter: &[COMDLG_FILTERSPEC]) -> Option<PathBuf> {
    // SAFETY: diálogo propio; la cadena se copia y se libera.
    unsafe {
        d.SetFileTypes(filter).ok()?;
        d.Show(Some(h)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s.map(PathBuf::from)
    }
}

fn choose_game(h: HWND) -> Option<PathBuf> {
    // SAFETY: COM iniciado en este hilo.
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetTitle(w!("Elige el programa del juego")).ok()?;
        let filter = [COMDLG_FILTERSPEC { pszName: w!("Programas"), pszSpec: w!("*.exe") }];
        picked(&windows::core::Interface::cast(&d).ok()?, h, &filter)
    }
}

fn save_report(h: HWND, text: &str) {
    // SAFETY: COM iniciado en este hilo.
    let path = unsafe {
        CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok().and_then(|d| {
            d.SetFileName(w!("informe-hw-overlay.json")).ok()?;
            d.SetDefaultExtension(w!("json")).ok()?;
            let filter = [COMDLG_FILTERSPEC { pszName: w!("Informe"), pszSpec: w!("*.json") }];
            picked(&windows::core::Interface::cast(&d).ok()?, h, &filter)
        })
    };
    let Some(path) = path else { return };
    let r = std::fs::write(path, text);
    with(|w| {
        w.app.say(r.map_or_else(|e| format!("No se ha podido guardar: {e}"), |()| "Informe guardado".into()));
        w.news();
    });
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: argumentos recibidos de Windows.
    let default = || unsafe { DefWindowProcW(h, m, w, l) };
    match m {
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            // SAFETY: pareja obligatoria para dar la zona por dibujada.
            unsafe { BeginPaint(h, &mut p) };
            // SAFETY: como arriba. Antes de dibujar: lo que se invalide al dibujar no debe perderse.
            let _ = unsafe { EndPaint(h, &p) };
            with(Window::paint);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_NEWS => {
            with(Window::news);
            if let Some(Some(text)) = with(|w| w.app.report.take()) {
                save_report(h, &text);
            }
        }
        WM_TIMER => {
            with(|win| match w.0 {
                TOAST => {
                    // SAFETY: temporizador propio.
                    let _ = unsafe { KillTimer(Some(h), TOAST) };
                    win.app.toast_left();
                    win.redraw();
                }
                UNSEEN => {
                    // SAFETY: temporizador propio.
                    let _ = unsafe { KillTimer(Some(h), UNSEEN) };
                    win.redraw();
                }
                _ => win.redraw(),
            });
        }
        WM_MOUSEMOVE => drop(with(|win| win.moved(point(l, win.dpi)))),
        WM_MOUSELEAVE => {
            with(|win| {
                win.mouse = None;
                win.aim();
            });
        }
        WM_LBUTTONDOWN => drop(with(|win| win.press(point(l, win.dpi)))),
        WM_LBUTTONUP => {
            let ask = with(|win| win.release(point(l, win.dpi)));
            // SAFETY: suelta la captura propia. Fuera de `with`: Windows avisa llamando aquí mismo.
            let _ = unsafe { ReleaseCapture() };
            attend(h, ask.unwrap_or(Ask::Nothing));
        }
        WM_CAPTURECHANGED => {
            with(|win| {
                // Otro programa se ha quedado el ratón a medio gesto.
                if win.down.take().is_some() {
                    win.app.sliding = None;
                    win.app.editor.drag = None;
                    win.redraw();
                }
            });
        }
        WM_MOUSEWHEEL => {
            with(|win| {
                if win.app.scroll_by((w.0 >> 16) as i16 as f32 * -0.75) {
                    win.redraw();
                }
            });
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => match with(|win| win.key(w.0 as u16)) {
            Some((true, ask)) => attend(h, ask),
            _ => return default(),
        },
        WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
            let hand = with(|w| w.hover.as_ref().is_some_and(|a| *a != Act::Timeline)).unwrap_or(false);
            // SAFETY: cursores del sistema.
            unsafe { SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok()) };
            return LRESULT(1);
        }
        WM_ACTIVATE => {
            with(|win| {
                if w.0 & 0xFFFF != WA_INACTIVE as usize {
                    win.app.refresh();
                }
                win.pace();
                win.redraw();
            });
        }
        WM_SIZE => {
            with(|win| {
                let hidden = w.0 as u32 == SIZE_MINIMIZED;
                win.app.hide(hidden);
                if hidden {
                    win.canvas.release();
                    win.app.scenery.release();
                }
                win.pace();
                win.redraw();
            });
        }
        WM_GETMINMAXINFO => {
            // SAFETY: Windows pasa una estructura válida en este mensaje.
            unsafe {
                let dpi = GetDpiForWindow(h).max(96) as f32 / 96.0;
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize =
                    POINT { x: (SMALLEST.0 * dpi) as i32, y: (SMALLEST.1 * dpi) as i32 };
            }
        }
        WM_DPICHANGED => {
            with(|win| {
                win.dpi = (w.0 & 0xFFFF) as f32;
                win.app.scenery.release();
            });
            // SAFETY: Windows propone el rectángulo nuevo en este mensaje.
            unsafe {
                let r = *(l.0 as *const RECT);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
            }
        }
        WM_DESTROY => {
            // Sin motor no hay nada que controlar desde el icono.
            let tray = with(|w| {
                w.app.link.stop();
                !w.leaving && w.app.engine == Engine::On
            });
            if tray == Some(true) {
                let _ = open_self(&["--tray"]);
            }
            // SAFETY: termina el bucle de este hilo.
            unsafe { PostQuitMessage(0) };
        }
        _ => return default(),
    }
    LRESULT(0)
}

/// Zona de trabajo del monitor en el que se abre.
fn area(test: Option<usize>) -> RECT {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, l: LPARAM) -> windows::core::BOOL {
        // SAFETY: la lista vive durante la enumeración.
        unsafe { (*(l.0 as *mut Vec<RECT>)).push(*r) };
        true.into()
    }
    let mut all: Vec<RECT> = vec![];
    // SAFETY: estructuras locales vivas durante las llamadas.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut all as isize));
        if let Some(r) = test.and_then(|n| all.get(n.checked_sub(1)?)) {
            return *r;
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY), &mut i);
        i.rcWork
    }
}

pub fn run(o: Options) -> Result<()> {
    // SAFETY: llamadas de arranque sobre ventanas propias o consultas.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if let Ok(h) = FindWindowW(CLASS, None) {
            // Ya está abierta: se trae delante.
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
            return Ok(());
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let module = GetModuleHandleW(None)?.into();
        let c = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: module,
            hIcon: LoadIconW(Some(module), PCWSTR(1 as _)).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&c);
        let a = area(o.test);
        // Se crea ya en su monitor para que tenga su escala.
        let title = HSTRING::from("HW Overlay");
        let h = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            &title,
            WS_OVERLAPPEDWINDOW,
            a.left,
            a.top,
            100,
            100,
            None,
            None,
            Some(module),
            None,
        )?;
        let dpi = GetDpiForWindow(h).max(96) as f32;
        let (w, t) = (a.right - a.left, a.bottom - a.top);
        let fit = |want: f32, room: i32| ((want * dpi / 96.0) as i32).min(room);
        let size = (fit(NORMAL.0, w), fit(NORMAL.1, t));
        let at = (a.left + (w - size.0) / 2, a.top + (t - size.1) / 2);
        let _ = SetWindowPos(h, None, at.0, at.1, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE);
        // Barra de título del mismo color que el fondo. Windows 10 la deja solo oscura.
        for (k, v) in
            [(DWMWA_USE_IMMERSIVE_DARK_MODE, 1u32), (DWMWA_CAPTION_COLOR, 0x0b0908), (DWMWA_TEXT_COLOR, 0xb2a7a2)]
        {
            let _ = DwmSetWindowAttribute(h, k, (&raw const v).cast(), 4);
        }
        let target = h.0 as isize;
        let link = Link::start(o.test.is_none() || o.launch, move || {
            let _ = PostMessageW(Some(HWND(target as _)), WM_NEWS, WPARAM(0), LPARAM(0));
        });
        let app = App::new(link.map_err(|e| windows::core::Error::new(E_FAIL, e.to_string()))?);
        let window = Window {
            h,
            app,
            canvas: Canvas::new(h, o.software)?,
            dpi,
            mouse: None,
            hover: None,
            down: None,
            focus: None,
            keyboard: false,
            smooth: false,
            test: o.test.is_some(),
            leaving: false,
        };
        WINDOW.with(|w| *w.borrow_mut() = Some(window));
        let _ = ShowWindow(h, if o.test.is_some() { SW_SHOWNOACTIVATE } else { SW_SHOWNORMAL });
        // Con la ventana abierta sobra el icono de la bandeja.
        if let Ok(old) = FindWindowW(tray::CLASS, None) {
            let _ = PostMessageW(Some(old), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        WINDOW.with(|w| w.borrow_mut().take());
    }
    Ok(())
}
