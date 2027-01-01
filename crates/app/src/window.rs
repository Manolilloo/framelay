//! Ventana de Windows: mensajes, ratón, teclado y cuándo hay que dibujar.

use crate::{
    app::{App, Ask},
    canvas::Canvas,
    chord::{self, Pressed},
    data::SPAN,
    inspect::Move,
    link::{Engine, Link},
    open_self, support, tray,
    ui::*,
};
use std::{cell::RefCell, path::PathBuf, time::Duration};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
        UI::{
            Controls::{Dialogs::*, WM_MOUSELEAVE},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};

const CLASS: PCWSTR = w!("framelay-ventana");
const WM_NEWS: u32 = WM_APP;
/// Avance de la gráfica: a 25 por segundo cada paso es de un píxel.
const SMOOTH: usize = 1;
const SMOOTH_MS: u32 = 40;
/// Mientras una pieza se aparta o el botón de apoyar se abre, al ritmo de la pantalla.
const SLIP_MS: u32 = 10;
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
    /// Cada cuánto se vuelve a dibujar sola, si hay algo que se mueve.
    smooth: Option<u32>,
    /// Primera mitad de una letra que Windows envía en dos veces.
    half: Option<u16>,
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
        app.editor.zoom = dpi / 96.0;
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
        let home = front && !a.hidden && a.page == Page::Home && a.back.is_none() && a.engine == Engine::On;
        let slip = a.page == Page::Overlay && a.editor.moving() || !a.hidden && a.cup.moving();
        let on = if slip { Some(SLIP_MS) } else { home.then_some(SMOOTH_MS) };
        if on != self.smooth {
            self.smooth = on;
            // SAFETY: temporizador de la ventana propia.
            unsafe {
                if let Some(ms) = on {
                    SetTimer(Some(self.h), SMOOTH, ms, None);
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
            Some(_) if self.app.drag(p) => self.redraw(),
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
            Some(Act::Slide(s)) => {
                self.app.finish(true);
                self.slide(s, p.0);
            }
            _ => self.app.press(self.down.as_ref(), p),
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
            _ if self.app.drop(p) => {}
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
        let vk = VIRTUAL_KEY(k);
        let editing = self.app.page == Page::Overlay && !self.app.editor.gallery;
        if alt {
            // Alt y flechas: cambia de sitio la pieza elegida.
            if editing && matches!(vk, VK_UP | VK_DOWN) && self.app.editor.draft.chosen.is_some() {
                self.app.nudge(vk == VK_DOWN);
                self.redraw();
                return (true, Ask::Nothing);
            }
            return (false, Ask::Nothing);
        }
        let mut ask = Ask::Nothing;
        if let Some(e) = &self.app.editor.entry {
            match vk {
                VK_RETURN if e.field == Field::Message => self.app.typed("\n"),
                VK_RETURN => drop(self.app.finish(true)),
                VK_ESCAPE => drop(self.app.finish(false)),
                VK_TAB => {
                    self.app.finish(true);
                    self.next_focus(shift);
                }
                VK_BACK => self.app.erase(false),
                VK_DELETE => self.app.erase(true),
                VK_LEFT => self.app.walk(Move::Left),
                VK_RIGHT => self.app.walk(Move::Right),
                VK_HOME => self.app.walk(Move::Home),
                VK_END => self.app.walk(Move::End),
                VK_A if ctrl => self.app.mark(),
                VK_C if ctrl => ask = Ask::Copy(e.text.clone()),
                VK_V if ctrl => ask = Ask::Paste,
                // Las letras llegan aparte, ya con sus tildes.
                _ => {}
            }
            self.redraw();
            return (true, ask);
        }
        match (vk, self.focus.clone().filter(|_| self.keyboard)) {
            (VK_TAB, _) if !ctrl => self.next_focus(shift),
            (VK_ESCAPE, _) if self.app.cancel() => self.down = None,
            (VK_ESCAPE, _) => {
                if self.app.editor.gallery {
                    self.app.browse(false);
                } else if self.app.editor.open.take().is_none() && editing {
                    self.app.act(Act::Empty);
                }
                (self.keyboard, self.app.confirm, self.app.back) = (false, None, None);
            }
            (VK_Z, _) if ctrl && editing => ask = self.app.act(Act::Do(if shift { Do::Redo } else { Do::Undo })),
            (VK_Y, _) if ctrl && editing => ask = self.app.act(Act::Do(Do::Redo)),
            (VK_DELETE, _) if editing => ask = self.app.act(Act::Do(Do::Remove)),
            (VK_RETURN | VK_SPACE, Some(a)) => {
                ask = self.app.act(a);
                if self.app.editor.entry.is_some() {
                    // El espacio que abre un campo no debe escribirse en él.
                    let mut m = MSG::default();
                    // SAFETY: mensaje de la ventana propia.
                    let _ = unsafe { PeekMessageW(&mut m, Some(self.h), WM_CHAR, WM_CHAR, PM_REMOVE) };
                }
            }
            (VK_LEFT, Some(Act::Mover)) => self.app.push(-0.02, 0.0),
            (VK_RIGHT, Some(Act::Mover)) => self.app.push(0.02, 0.0),
            (VK_UP, Some(Act::Mover)) => self.app.push(0.0, -0.02),
            (VK_DOWN, Some(Act::Mover)) => self.app.push(0.0, 0.02),
            (k @ (VK_LEFT | VK_RIGHT), Some(Act::Slide(s))) => {
                self.app.step(s, if k == VK_LEFT { -1.0 } else { 1.0 });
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
            (VK_1 | VK_2 | VK_3 | VK_4 | VK_5, _) if ctrl => {
                let p = [Page::Home, Page::Overlay, Page::Games, Page::Settings, Page::Mail][(k - VK_1.0) as usize];
                ask = self.app.act(Act::Go(p));
            }
            _ => return (false, Ask::Nothing),
        }
        self.redraw();
        (true, ask)
    }

    /// Una letra ya compuesta por Windows.
    fn typed(&mut self, unit: u16) {
        let pair = self.half.take();
        if (0xD800..0xDC00).contains(&unit) {
            self.half = Some(unit);
            return;
        }
        if let Ok(s) = String::from_utf16(&pair.into_iter().chain([unit]).collect::<Vec<_>>())
            && self.app.editor.entry.is_some()
        {
            self.app.typed(&s);
            self.redraw();
        }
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
        Ask::Setup(n) => drop(with(|w| {
            w.app.link.tool("setup", n.args().iter().map(|a| (*a).to_owned()).collect(), h.0 as isize);
            w.redraw();
        })),
        Ask::Close => drop(with(|w| w.leaving = true)),
        Ask::Color(now) => {
            if let Some(c) = choose_color(h, now) {
                with(|w| {
                    w.app.colored(c);
                    w.redraw();
                });
            }
        }
        Ask::Copy(s) => {
            if copy(h, &s).is_none() {
                with(|w| w.app.say("Windows no ha dejado copiarlo. Prueba otra vez"));
            }
            with(Window::news);
        }
        Ask::Paste => {
            let s = pasted(h).unwrap_or_default();
            with(|w| w.app.paste(&s));
            with(Window::news);
        }
        Ask::Support => {
            if !browse(h) {
                let page = support::PAGE.rsplit("//").next().unwrap_or_default();
                with(|w| w.app.say(format!("No se ha podido abrir el navegador. La página es {page}")));
                with(Window::news);
            }
        }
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

/// Abre la página de donaciones en el navegador de siempre. El programa no se conecta a ella.
fn browse(h: HWND) -> bool {
    let page = HSTRING::from(support::PAGE);
    // SAFETY: cadenas vivas durante la llamada; la dirección es fija.
    let r = unsafe { ShellExecuteW(Some(h), w!("open"), &page, None, None, SW_SHOWNORMAL) };
    // Windows devuelve más de 32 si lo ha conseguido.
    r.0 as usize > 32
}

/// Diálogo de colores de Windows. Los suyos llevan el rojo al final.
fn choose_color(h: HWND, now: u32) -> Option<u32> {
    let turn = |c: u32| (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff;
    let mut own = [COLORREF(turn(now)); 16];
    let mut c = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: h,
        rgbResult: COLORREF(turn(now)),
        lpCustColors: own.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR,
        ..Default::default()
    };
    // SAFETY: estructura y lista vivas durante la llamada.
    unsafe { ChooseColorW(&mut c) }.as_bool().then(|| turn(c.rgbResult.0))
}

const CF_UNICODETEXT: u32 = 13;

fn copy(h: HWND, s: &str) -> Option<()> {
    let t: Vec<u16> = s.encode_utf16().chain([0]).collect();
    // SAFETY: el bloque es de Windows desde que lo acepta; hasta entonces se libera aquí.
    unsafe {
        OpenClipboard(Some(h)).ok()?;
        let done = EmptyClipboard().ok().and_then(|()| {
            let m = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2).ok()?;
            let p = GlobalLock(m).cast::<u16>();
            if !p.is_null() {
                p.copy_from_nonoverlapping(t.as_ptr(), t.len());
                let _ = GlobalUnlock(m);
                if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(m.0))).is_ok() {
                    return Some(());
                }
            }
            let _ = GlobalFree(Some(m));
            None
        });
        let _ = CloseClipboard();
        done
    }
}

fn pasted(h: HWND) -> Option<String> {
    // SAFETY: el bloque es de Windows y solo se lee, sin pasar de su tamaño, con el portapapeles abierto.
    unsafe {
        OpenClipboard(Some(h)).ok()?;
        let text = GetClipboardData(CF_UNICODETEXT).ok().and_then(|d| {
            let m = HGLOBAL(d.0);
            let p = GlobalLock(m).cast::<u16>();
            if p.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(p, (GlobalSize(m) / 2).min(100_000));
            let end = all.iter().position(|c| *c == 0).unwrap_or(all.len());
            let s = String::from_utf16_lossy(&all[..end]);
            let _ = GlobalUnlock(m);
            Some(s)
        });
        let _ = CloseClipboard();
        text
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
            d.SetFileName(w!("informe-framelay.json")).ok()?;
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
                    win.app.cancel();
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
        WM_CHAR => drop(with(|win| win.typed(w.0 as u16))),
        WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
            let shape = with(|w| match w.down.as_ref().or(w.hover.as_ref()) {
                None | Some(Act::Timeline | Act::Empty) => IDC_ARROW,
                Some(Act::Piece(_) | Act::Osd | Act::Mover) => IDC_SIZEALL,
                Some(Act::Grip) => IDC_SIZEWE,
                Some(Act::Type(_)) => IDC_IBEAM,
                _ => IDC_HAND,
            });
            // SAFETY: cursores del sistema.
            unsafe { SetCursor(LoadCursorW(None, shape.unwrap_or(IDC_ARROW)).ok()) };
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
        let title = HSTRING::from("Framelay");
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
        let link = Link::start(
            o.test.is_none() || o.launch,
            o.test.is_none(),
            Box::new(move || drop(PostMessageW(Some(HWND(target as _)), WM_NEWS, WPARAM(0), LPARAM(0)))),
        );
        let mut app = App::new(link.map_err(|e| windows::core::Error::new(E_FAIL, e.to_string()))?);
        // El juego estará en la pantalla principal: la vista previa usa su tamaño.
        let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let (mut mx, mut my) = (96, 96);
        let _ = GetDpiForMonitor(main, MDT_EFFECTIVE_DPI, &mut mx, &mut my);
        let side = |i| GetSystemMetrics(i).max(1) as f32;
        app.editor.screen = (side(SM_CXSCREEN), side(SM_CYSCREEN), mx.max(96) as f32 / 96.0);
        let mut animated = windows::core::BOOL(1);
        let to = Some((&raw mut animated).cast());
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, to, Default::default());
        app.editor.still = !animated.as_bool();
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
            smooth: None,
            half: None,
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
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        WINDOW.with(|w| w.borrow_mut().take());
    }
    Ok(())
}
