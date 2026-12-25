//! El motor completo: fuentes, teclas, perfiles, API, registro y overlay. No escribe en pantalla:
//! funciona igual con la consola, con una interfaz o sin nada delante.

use crate::overlay::OverlayProcess;
use framelay_diagnostics::{Entry, Facts, Level, Log, Observer, UsageMeter, report};
use framelay_engine::Engine;
use framelay_ipc::{PIPE, Server};
use framelay_providers::Target;
use framelay_runtime::{Api, OverlaySlot, OverlayStatus, Runtime, Settings, SetupSlot, State, Visibility, visibility};
use framelay_setup::{Fps, Order, Phase, Updater, window_open};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Líneas del registro que acompañan a un informe.
pub const LOG_LINES: usize = 300;
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Los permisos no cambian solos: basta con mirarlos de vez en cuando.
const PERMITS_EVERY: Duration = Duration::from_secs(5);
/// Tiempo sin ningún juego antes de actualizar: que no sea justo al pasar de uno a otro.
const CALM: Duration = Duration::from_secs(60);

pub struct Options {
    pub config: PathBuf,
    /// Carpeta del registro, o ninguna para no escribirlo.
    pub logs: Option<PathBuf>,
    /// Proceso cuyos fotogramas se miden, en vez del que se detecte.
    pub follow: Option<u32>,
    pub overlay: bool,
    pub renderer: Option<String>,
    /// De dónde vienen las versiones nuevas, o ninguna para no buscarlas.
    pub updates: Option<Order>,
}

/// Permisos y actualizaciones.
struct Care {
    slot: SetupSlot,
    updater: Option<Updater>,
    fps: Fps,
    sensors: &'static str,
    looked: Option<Instant>,
    played: Instant,
    phase: Phase,
}

impl Care {
    fn new(slot: SetupSlot, updater: Option<Updater>) -> Self {
        let now = Instant::now();
        Self { slot, updater, fps: Fps::Missing, sensors: "", looked: None, played: now, phase: Phase::Waiting }
    }

    /// Devuelve si ha cambiado algo, y un problema que anotar.
    fn tick(&mut self, playing: bool, auto: bool) -> (bool, Option<String>) {
        let now = Instant::now();
        if self.looked.is_none_or(|t| t.elapsed() >= PERMITS_EVERY) {
            self.looked = Some(now);
            // Quien ya puede, puede hasta que cierre sesión.
            if self.fps != Fps::Ok {
                self.fps = framelay_setup::fps();
            }
            self.sensors = match () {
                () if framelay_setup::sensors_installed() => "on",
                () if crate::setup::bundled().is_some() => "off",
                () => "unavailable",
            };
        }
        if playing {
            self.played = now;
        }
        let mut problem = None;
        if let Some(u) = &self.updater {
            u.set_auto(auto);
            let ready = u.status().phase == Phase::Ready;
            let asked = self.slot.asked_to_update();
            if asked && !ready {
                u.check_now();
            }
            let open = window_open();
            if ready && (asked || (u.may_install_alone() && !open && self.played.elapsed() > CALM)) {
                problem = u.install(open).err();
            }
        }
        let update = self.updater.as_ref().map(Updater::status);
        let phase = update.as_ref().map_or(Phase::Waiting, |s| s.phase);
        if std::mem::replace(&mut self.phase, phase) != phase && phase == Phase::Failed {
            problem = problem.or(update.as_ref().and_then(|s| s.error.clone()));
        }
        let version = env!("CARGO_PKG_VERSION");
        let all = json!({ "version": version, "fps": self.fps, "sensors": self.sensors, "update": update });
        (self.slot.set(all), problem)
    }
}

pub struct Session {
    // En este orden se sueltan si no se llega a llamar a `stop`: primero, lo que depende del resto.
    overlay: Option<OverlayProcess>,
    server: Option<Server>,
    runtime: Arc<Runtime>,
    engine: Arc<Engine>,
    log: Option<Arc<Log>>,
    slot: OverlaySlot,
    care: Care,
    observer: Observer,
    meter: UsageMeter,
    notes: Vec<String>,
    visibility: Visibility,
    looked: Option<Instant>,
    started: Instant,
    quit: Arc<AtomicBool>,
}

/// Deja constancia de los fallos internos antes de seguir con el tratamiento normal.
fn log_panics(log: &Arc<Log>) {
    let (log, before) = (Arc::downgrade(log), std::panic::take_hook());
    std::panic::set_hook(Box::new(move |p| {
        if let Some(l) = log.upgrade() {
            let thread = std::thread::current().name().unwrap_or("?").to_owned();
            l.write(Entry::new(Level::Error, "panic").with("thread", thread).with("what", p.to_string()));
        }
        before(p);
    }));
}

impl Session {
    /// `engine`: ya en marcha, con las fuentes elegidas.
    pub fn start(engine: Engine, target: Target, o: Options) -> std::io::Result<Self> {
        let started = Instant::now();
        let engine = Arc::new(engine);
        let mut notes = vec![];
        // Se mira antes de escribir nada nuevo.
        let unclean = o.logs.as_ref().and_then(|d| Log::unclean_end(d));
        let open = |d: &PathBuf| {
            Log::open(d).map(Arc::new).map_err(|m| notes.push(format!("sin registro en archivo: {m}"))).ok()
        };
        let log = o.logs.as_ref().and_then(open);
        let write = |x: Entry| log.iter().for_each(|l| l.write(x.clone()));
        if let Some(l) = &log {
            log_panics(l);
        }
        if let Some(t) = &unclean {
            write(Entry::new(Level::Warn, "previous_session_unclean").with("last_seen", t));
        }
        let version = env!("CARGO_PKG_VERSION");
        write(Entry::new(Level::Info, "start").with("version", version).with("system", framelay_diagnostics::system()));
        // Con un proceso fijo manda el usuario, no la detección.
        let set_target = Box::new(move |p| target.set(o.follow.or(p)));
        let (settings, quit) = (Settings::new(o.config.clone()), Arc::<AtomicBool>::default());
        let runtime = Runtime::start(engine.clone(), o.config, set_target).map(Arc::new).inspect_err(|m| {
            write(Entry::new(Level::Error, "start_failed").with("reason", m.to_string()));
        })?;
        let slot = OverlaySlot::default();
        let make_report = {
            let (e, r, log, meter) = (engine.clone(), runtime.clone(), log.clone(), Mutex::new(UsageMeter::default()));
            let slot = slot.clone();
            move || {
                let usage = meter.lock().unwrap_or_else(|e| e.into_inner()).read();
                let lines = log.as_ref().map(|l| l.tail(LOG_LINES)).unwrap_or_default();
                report(&e, Some(&r.state()), &visibility(&e.snapshot()), slot.get(), usage, lines)
            }
        };
        let setup = SetupSlot::default();
        let updater = o.updates.map(|w| Updater::start(w, runtime.auto_update())).transpose()?;
        let mut care = Care::new(setup.clone(), updater);
        // Antes de atender a nadie: que no salga un aviso que no toca.
        care.tick(true, runtime.auto_update());
        let api = Api {
            overlay: slot.clone(),
            setup,
            engine: engine.clone(),
            control: runtime.clone(),
            report: Box::new(make_report),
            settings,
            quit: quit.clone(),
        };
        let server = match Server::start(PIPE, Arc::new(api)) {
            Ok(s) => {
                runtime.on_change(Box::new(s.notifier()));
                Some(s)
            }
            Err(m) => {
                write(Entry::new(Level::Warn, "api_unavailable").with("reason", m.to_string()));
                notes.push("otra instancia del motor ya atiende a los demás programas".into());
                None
            }
        };
        // Sin API no tendría de dónde leer.
        let mut overlay = None;
        if o.overlay && server.is_some() {
            match OverlayProcess::new(o.renderer.as_deref(), o.follow) {
                Ok(o) => overlay = Some(o),
                Err(m) => {
                    write(Entry::new(Level::Error, "overlay_process").with("reason", m.to_string()));
                    notes.push(format!("sin overlay: {m}"));
                }
            }
        }
        Ok(Self {
            overlay,
            server,
            runtime,
            engine,
            log,
            slot,
            care,
            observer: Observer::default(),
            meter: UsageMeter::default(),
            notes,
            visibility: Visibility::Unknown,
            looked: None,
            started,
            quit,
        })
    }

    /// Mantiene abierto el overlay y anota lo que cambia. Hay que llamarla a menudo; casi siempre
    /// vuelve sin hacer nada.
    pub fn tick(&mut self) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK_EVERY) {
            return;
        }
        self.looked = Some(Instant::now());
        if let Some(m) = self.overlay.as_mut().and_then(OverlayProcess::check) {
            self.write(Entry::new(Level::Warn, "overlay_process").with("reason", m));
        }
        // Aunque ya esté resuelto: entre dos miradas puede fallar y arreglarse.
        for m in self.slot.take_errors() {
            self.write(Entry::new(Level::Error, "render_error").with("reason", m));
        }
        let (changed, problem) = self.care.tick(self.state().view.app.is_some(), self.runtime.auto_update());
        if let (true, Some(s)) = (changed, &self.server) {
            s.notifier()();
        }
        if let Some(m) = problem {
            self.write(Entry::new(Level::Warn, "update").with("reason", m));
        }
        self.visibility = visibility(&self.engine.snapshot());
        if self.log.is_some() {
            let facts = Facts::collect(&self.engine, self.state(), self.visibility.clone(), self.slot.get());
            let mut news = self.observer.update(facts);
            news.extend(self.observer.usage(self.started.elapsed(), || self.meter.read()));
            news.into_iter().for_each(|x| self.write(x));
        }
    }

    fn write(&self, x: Entry) {
        if let Some(l) = &self.log {
            l.write(x);
        }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn state(&self) -> State {
        self.runtime.state()
    }

    /// Aumenta con cada cambio de `state`.
    pub fn revision(&self) -> u64 {
        self.runtime.revision()
    }

    /// Otro programa ha pedido cerrar el motor. Hay que llamar a `stop`.
    pub fn asked_to_quit(&self) -> bool {
        self.quit.load(Ordering::Relaxed)
    }

    pub fn visibility(&self) -> &Visibility {
        &self.visibility
    }

    pub fn overlay_status(&self) -> Option<OverlayStatus> {
        self.slot.get()
    }

    /// Lo que no se ha podido poner en marcha, sin que impida lo demás.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Primero la API: nadie debe preguntar a un motor a medio cerrar.
    pub fn stop(mut self) {
        let usage = self.log.is_some().then(|| self.meter.read());
        let Self { overlay, server, runtime, engine, log, started, .. } = self;
        drop(overlay);
        drop(server);
        // Al soltar la última referencia se liberan las teclas y el motor queda solo.
        drop(runtime);
        let late = Arc::into_inner(engine).map(|mut e| e.stop(Duration::from_secs(4))).unwrap_or_default();
        if let Some(l) = log {
            let bye = Entry::new(Level::Info, "stop").with("up_seconds", started.elapsed().as_secs());
            l.write(bye.with("late", late).with("process", usage));
        }
    }
}
