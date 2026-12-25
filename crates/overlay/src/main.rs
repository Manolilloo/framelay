//! El overlay: enseña los datos del motor sobre el juego, sin entrar en él.
//! Proceso aparte: si falla, ni el motor ni el juego se enteran.
#![windows_subsystem = "windows"]

mod follow;
mod model;
mod place;
mod recovery;
mod render;
mod window;

use framelay_ipc::{Client, PIPE, Signal};
use framelay_osd::{Fonts, Keep, layout};
use model::{Content, Frame};
use place::{Situation, Spot};
use recovery::Recovery;
use render::{Kind, Surface};
use serde_json::{Value, json};
use std::{
    io,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use window::WM_SCREEN;
use windows::Win32::{
    Foundation::*,
    System::Threading::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
use windows::core::w;

/// Hay algo nuevo del motor.
const WM_NEWS: u32 = WM_APP;
/// Cada cuánto se comprueba si la ventana del juego se ha movido o tapado.
const FOLLOW_MS: u32 = 500;
const PERIOD_MS: u32 = 250;
/// Lo que tarda el panel en abrirse o cerrarse.
const SLIDE: Duration = Duration::from_millis(240);
const TIMEOUT: Duration = Duration::from_secs(5);
const REPORT_EVERY: Duration = Duration::from_secs(4);

struct Args {
    kind: Option<Kind>,
    /// Termina cuando lo haga este proceso.
    parent: Option<u32>,
    /// Sigue a este proceso en vez de a la aplicación activa. Para pruebas.
    follow: Option<u32>,
    /// Fallos de dibujo que se simulan, para probar la recuperación.
    fail: u32,
}

fn args() -> Args {
    let mut a = Args { kind: None, parent: None, follow: None, fail: 0 };
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        let v = it.next().unwrap_or_default();
        match x.as_str() {
            "--renderer" if v == "layered" => a.kind = Some(Kind::Layered),
            "--renderer" if v == "gpu" => a.kind = Some(Kind::Gpu),
            "--parent" => a.parent = v.parse().ok(),
            "--follow" => a.follow = v.parse().ok(),
            "--fail" => a.fail = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    a
}

/// Lo que comparten el hilo que habla con el motor y el que dibuja.
#[derive(Default)]
struct Shared {
    connected: bool,
    frame: Frame,
    status: Value,
}

struct Link {
    shared: Mutex<Shared>,
    /// Hay un estado nuevo que contar al motor.
    speak: Signal,
}

impl Link {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn session(link: &Link, news: &dyn Fn()) -> io::Result<()> {
    let mut c = Client::connect(PIPE, TIMEOUT)?;
    c.request("subscribe", json!({ "period_ms": PERIOD_MS }), TIMEOUT)?.map_err(io::Error::other)?;
    let mut said = None::<(Instant, Value)>;
    loop {
        let e = c.event_or(&link.speak, Duration::from_secs(1))?;
        if let Some(e) = e {
            let mut s = link.lock();
            let mut new = !std::mem::replace(&mut s.connected, true);
            // Un mensaje que no se entiende no debe cerrar el overlay.
            new |= s.frame.apply(e, Instant::now()).unwrap_or(false);
            let wants = s.frame.wants();
            drop(s);
            for w in wants {
                let ask = json!({ "device": w.device, "metric": w.metric, "window_ms": w.window_ms });
                if let Ok(h) = c.request("history", ask, TIMEOUT)? {
                    new |= link.lock().frame.set_trail(&w.chart, &h);
                }
            }
            if new {
                news();
            }
        }
        link.speak.clear();
        let status = link.lock().status.clone();
        let due = said.as_ref().is_none_or(|(t, last)| *last != status || t.elapsed() >= REPORT_EVERY);
        if !status.is_null() && due {
            said = Some((Instant::now(), status.clone()));
            let _ = c.request("overlay_status", status, TIMEOUT)?;
        }
    }
}

/// ¿Tiene Windows quitadas las animaciones?
fn still() -> bool {
    let mut on = windows::core::BOOL(1);
    // SAFETY: Windows escribe un BOOL en una variable propia.
    let r = unsafe {
        let v = Some((&raw mut on).cast());
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, v, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    r.is_ok() && !on.as_bool()
}

fn alive(pid: u32) -> bool {
    // SAFETY: identificador propio, cerrado al terminar.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return false };
        let r = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(h);
        r
    }
}

fn talk(link: Arc<Link>, thread: u32, parent: Option<u32>) {
    // SAFETY: mensajes sin punteros a un hilo propio que ya tiene cola.
    let post = |m| drop(unsafe { PostThreadMessageW(thread, m, WPARAM(0), LPARAM(0)) });
    while parent.is_none_or(alive) {
        let _ = session(&link, &|| post(WM_NEWS));
        // Sin motor no hay datos: mejor nada en pantalla que cifras viejas.
        let mut s = link.lock();
        if std::mem::take(&mut s.connected) {
            s.frame = Frame::default();
            drop(s);
            post(WM_NEWS);
        } else {
            drop(s);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    post(WM_QUIT);
}

struct Overlay {
    link: Arc<Link>,
    follow: Option<u32>,
    fonts: Fonts,
    /// Lo que ha ocupado cada pieza: si no solo creciera, bailaría con cada cifra.
    keep: Keep,
    recovery: Recovery,
    surface: Option<Surface>,
    retry_at: Option<Instant>,
    error: Option<String>,
    shown: bool,
    presentation: u32,
    /// Lo último dibujado, para no repetir trabajo.
    drawn: Option<(Content, place::Place)>,
    size: Option<(i32, i32)>,
    /// Desde qué alto se está abriendo o cerrando, y desde cuándo.
    slide: Option<(i32, Instant)>,
    /// Alto al terminar.
    tall: i32,
    /// Windows tiene quitadas las animaciones.
    still: bool,
    /// El reloj rápido: solo existe mientras algo se mueve.
    fast: usize,
    front: isize,
    fail: u32,
}

impl Overlay {
    fn update(&mut self) {
        let mut f = self.link.lock().frame.clone();
        if let (Some(pid), true) = (self.follow, f.visible) {
            f.app = Some(model::App { pid, game: Some(json!("test")), foreground: follow::is_front(pid) });
        }
        if f.presentation != self.presentation {
            self.presentation = f.presentation;
            self.surface = None;
            self.recovery.restart();
            (self.shown, self.drawn, self.retry_at) = (false, None, None);
        }
        let mut reason = None;
        let mut monitor = None;
        let spot = Spot { at: f.content.design.at, offset: f.content.offset, stuck: f.content.design.stuck };
        let place =
            if f.visible { follow::find(f.app.as_ref(), self.size, spot, f.content.blocked.is_some()) } else { None };
        if !f.visible {
            reason = Some("oculto por el usuario o por el perfil".to_owned());
        } else if f.is_empty() {
            reason = Some("esperando los primeros datos".to_owned());
        } else if let Some(p) = place {
            let (w, h) = p.monitor.size();
            monitor = Some([w as u32, h as u32, p.dpi * 100 / 96]);
            reason = place::hidden(p.situation).map(str::to_owned);
            if let Some(advice) = &f.content.blocked {
                // Situación por defecto: se ha encontrado otro monitor.
                let moved = p.situation == Situation::default();
                let note = if moved { "se muestra en otro monitor" } else { "no se verá" };
                reason = Some(format!("{note}: {advice}"));
            }
        }
        let hide = f.is_empty() || place.is_none_or(|p| place::hidden(p.situation).is_some());
        if hide {
            self.show(false);
        } else if let Some(p) = place
            && self.retry_at.is_none_or(|t| Instant::now() >= t)
        {
            self.present(f, p, spot);
        }
        if self.slide.is_none() && self.fast != 0 {
            // SAFETY: temporizador creado en este hilo.
            let _ = unsafe { KillTimer(None, std::mem::take(&mut self.fast)) };
        }
        let status = json!({
            "renderer": self.recovery.kind().name(),
            "shown": self.shown,
            "reason": reason,
            "error": self.error,
            "monitor": monitor,
        });
        let mut s = self.link.lock();
        if s.status != status {
            s.status = status;
            self.link.speak.set();
        }
    }

    fn show(&mut self, yes: bool) {
        if self.shown != yes
            && let Some(s) = &self.surface
        {
            s.window().show(yes);
            self.shown = yes;
        }
    }

    fn present(&mut self, f: Frame, p: place::Place, spot: Spot) {
        let pid = f.app.as_ref().map(|a| a.pid);
        let c = f.content;
        let same = self.drawn.as_ref().is_some_and(|(a, b)| *a == c && (b.area, b.dpi) == (p.area, p.dpi));
        if !same || self.slide.is_some() || self.surface.is_none() {
            match self.draw(&c, p, spot) {
                Ok(()) => {
                    self.recovery.worked();
                    self.error = None;
                    self.drawn = Some((c, p));
                }
                Err(e) => {
                    // Reinicio del driver, cambio de GPU…: se rehace todo desde cero.
                    self.error = Some(format!("{}: {}", self.recovery.kind().name(), e));
                    self.surface = None;
                    (self.shown, self.drawn) = (false, None);
                    self.retry_at = Some(Instant::now() + self.recovery.failed());
                    return;
                }
            }
        }
        self.retry_at = None;
        self.show(true);
        // SAFETY: sin argumentos.
        let front = unsafe { GetForegroundWindow() }.0 as isize;
        if let Some(s) = &self.surface
            && (std::mem::replace(&mut self.front, front) != front || pid.is_some_and(|p| s.window().is_below(p)))
        {
            s.window().raise();
        }
    }

    /// Alto que toca ahora: si una pieza aparece o se va, el panel se abre o se cierra en vez de saltar.
    fn slid(&mut self, c: &Content, to: i32) -> i32 {
        let before = std::mem::replace(&mut self.tall, to);
        let same = self.shown && self.drawn.as_ref().is_some_and(|d| d.0.design == c.design);
        if !same || self.still {
            self.slide = None;
        } else if before != to {
            self.slide = Some((self.size.map_or(before, |s| s.1), Instant::now()));
            if self.fast == 0 {
                // SAFETY: temporizador del propio hilo.
                self.fast = unsafe { SetTimer(None, 0, 16, None) };
            }
        }
        let Some((from, start)) = self.slide else { return to };
        let t = start.elapsed().as_secs_f32() / SLIDE.as_secs_f32();
        if t >= 1.0 {
            self.slide = None;
            return to;
        }
        place::between(from, to, t)
    }

    fn draw(&mut self, c: &Content, p: place::Place, spot: Spot) -> windows::core::Result<()> {
        if self.drawn.as_ref().is_none_or(|(a, b)| a.design != c.design || b.dpi != p.dpi) {
            self.keep.clear();
        }
        let room = p.area.size();
        let mut layout = layout(&mut self.fonts, &c.design, &c.feed(), place::scale(p.dpi), room, &mut self.keep)?;
        layout.size.1 = self.slid(c, layout.size.1);
        let at = place::position(p.area, layout.size, spot, p.dpi);
        let surface = match &mut self.surface {
            Some(s) => s,
            None => self.surface.insert(Surface::new(self.recovery.kind())?),
        };
        surface.draw(&layout, at)?;
        if self.fail > 0 {
            self.fail -= 1;
            return Err(windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED.into());
        }
        self.size = Some(layout.size);
        Ok(())
    }
}

fn main() -> windows::core::Result<()> {
    let a = args();
    // SAFETY: llamadas de arranque del propio proceso e hilo.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Dos overlays a la vez se taparían. Windows cierra el identificador al terminar.
        let _one = CreateMutexW(None, false, w!(r"Local\framelay-window"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            std::process::exit(3);
        }
        let mut m = MSG::default();
        // Crea la cola de mensajes antes de que otro hilo escriba en ella.
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        let link = Arc::new(Link { shared: Mutex::default(), speak: Signal::new().map_err(|_| E_FAIL)? });
        let (l, thread) = (link.clone(), GetCurrentThreadId());
        let run = move || talk(l, thread, a.parent);
        std::thread::Builder::new().name("framelay-overlay-ipc".into()).spawn(run).map_err(|_| E_FAIL)?;
        let mut o = Overlay {
            link,
            follow: a.follow,
            fonts: Fonts::new()?,
            keep: Keep::new(),
            recovery: Recovery::new(a.kind),
            surface: None,
            retry_at: None,
            error: None,
            shown: false,
            presentation: 0,
            drawn: None,
            size: None,
            slide: None,
            tall: 0,
            still: still(),
            fast: 0,
            front: 0,
            fail: a.fail,
        };
        SetTimer(None, 0, FOLLOW_MS, None);
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.hwnd.is_invalid() && matches!(m.message, WM_NEWS | WM_TIMER | WM_SCREEN) {
                o.update();
            } else {
                DispatchMessageW(&m);
            }
        }
    }
    Ok(())
}
