//! Hilo que escucha las teclas, la ventana activa y el archivo de configuración.

use crate::{Controller, Event, View, Watch, plan};
use framelay_config::{Change, ConfigFile};
use framelay_engine::{Engine, ProviderState, ProviderStatus, SensorSnapshot};
use framelay_hotkeys::{Action, Manager, Status, WindowsRegistrar, alt_gr_character};
use framelay_metrics::Category;
use framelay_process::{Desktop, Tracker};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::Duration,
};
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::{
        GetMessageW, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer, WM_APP, WM_HOTKEY,
        WM_QUIT, WM_TIMER,
    },
};

/// Cada cuánto se mira la ventana activa y el archivo.
const TICK_MS: u32 = 500;
/// Acción pedida por la API, con su posición en `Action::ALL`.
const WM_ACTION: u32 = WM_APP;
/// Mirar ya el archivo y lo que piden otros programas.
const WM_LOOK: u32 = WM_APP + 1;
/// Vueltas entre reintentos de las teclas ocupadas (10 s).
const RETRY_TICKS: u32 = 20;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct State {
    /// Aumenta con cada cambio.
    pub revision: u64,
    #[serde(flatten)]
    pub view: View,
    pub hotkeys: Vec<Status>,
    /// El archivo tiene un error y sigue vigente la configuración anterior.
    pub config_error: Option<String>,
    pub warnings: Vec<String>,
}

type Watches = Arc<Mutex<BTreeMap<u64, Watch>>>;
type Notify = Arc<Mutex<Option<Box<dyn Fn() + Send>>>>;

pub struct Runtime {
    state: Arc<Mutex<State>>,
    watches: Watches,
    notify: Notify,
    auto_update: Arc<AtomicBool>,
    thread: Option<(u32, JoinHandle<()>)>,
}

/// Fija el proceso cuyos fotogramas se miden, o ninguno para seguir la ventana activa.
pub type SetTarget = Box<dyn Fn(Option<u32>) + Send>;

fn lock(s: &Mutex<State>) -> MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl Runtime {
    pub fn start(engine: Arc<Engine>, config: PathBuf, target: SetTarget) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let notify = Notify::default();
        let watches = Watches::default();
        let auto_update = Arc::new(AtomicBool::new(true));
        let (n, w, a) = (notify.clone(), watches.clone(), auto_update.clone());
        let run = move || {
            let mut s = Service::new(engine, config, target, n, w, a);
            s.tick();
            let mut m = MSG::default();
            // SAFETY: mensajes del propio hilo, sin ventanas.
            unsafe {
                // Crea la cola antes de anunciar el hilo; si no, se perdería la orden de parar.
                PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let _ = tx.send((GetCurrentThreadId(), s.state.clone()));
                let timer = SetTimer(std::ptr::null_mut(), 0, TICK_MS, None);
                while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
                    match m.message {
                        WM_TIMER => s.tick(),
                        WM_HOTKEY => s.hotkey(m.wParam as i32),
                        WM_ACTION => s.act(Action::ALL.get(m.wParam).copied()),
                        WM_LOOK => s.tick(),
                        _ => {}
                    }
                }
                KillTimer(std::ptr::null_mut(), timer);
            }
        };
        let h = std::thread::Builder::new().name("framelay-runtime".into()).spawn(run)?;
        let (id, state) = rx.recv().map_err(std::io::Error::other)?;
        Ok(Self { state, watches, notify, auto_update, thread: Some((id, h)) })
    }

    /// Se llama tras cada cambio de estado, desde el hilo de las teclas: debe volver enseguida.
    pub fn on_change(&self, f: Box<dyn Fn() + Send>) {
        *self.notify.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// Hace lo mismo que la tecla correspondiente.
    pub fn act(&self, a: Action) {
        let i = Action::ALL.iter().position(|x| *x == a);
        if let Some(i) = i {
            self.post(WM_ACTION, i);
        }
    }

    fn post(&self, message: u32, w: usize) {
        if let Some((id, _)) = &self.thread {
            // SAFETY: el hilo tiene cola de mensajes desde antes de anunciarse.
            unsafe { PostThreadMessageW(*id, message, w, 0) };
        }
    }

    /// Aplica ya los cambios del archivo, sin esperar a la siguiente vuelta.
    pub fn reload(&self) {
        self.post(WM_LOOK, 0);
    }

    /// Lo que un programa quiere al día, o nada.
    pub fn watch(&self, client: u64, w: Option<Watch>) {
        let mut all = self.watches.lock().unwrap_or_else(|e| e.into_inner());
        let old = match &w {
            Some(w) => all.insert(client, w.clone()),
            None => all.remove(&client),
        };
        drop(all);
        if old != w {
            self.post(WM_LOOK, 0);
        }
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    pub fn revision(&self) -> u64 {
        lock(&self.state).revision
    }

    /// Si la configuración permite actualizar solo. El motor no lo hace: lo consulta quien lo abre.
    pub fn auto_update(&self) -> bool {
        self.auto_update.load(Ordering::Relaxed)
    }

    /// Libera las teclas y devuelve el motor a su funcionamiento normal.
    pub fn stop(&mut self) {
        if let Some((id, h)) = self.thread.take() {
            // SAFETY: el hilo tiene cola de mensajes desde antes de anunciarse.
            unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
            let _ = h.join();
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Service {
    engine: Arc<Engine>,
    file: ConfigFile,
    target: SetTarget,
    controller: Controller,
    tracker: Tracker,
    desktop: Desktop,
    hotkeys: Manager<WindowsRegistrar>,
    sources: BTreeMap<String, String>,
    disabled: Vec<String>,
    paces: (Option<Duration>, BTreeMap<Category, Duration>),
    /// Lo que piden otros programas, y lo que ya está en el plan.
    watches: Watches,
    watched: Vec<Watch>,
    config_error: Option<String>,
    ticks: u32,
    state: Arc<Mutex<State>>,
    notify: Notify,
    auto_update: Arc<AtomicBool>,
}

impl Service {
    fn new(
        engine: Arc<Engine>,
        config: PathBuf,
        target: SetTarget,
        notify: Notify,
        watches: Watches,
        auto_update: Arc<AtomicBool>,
    ) -> Self {
        let controller = Controller::new(Default::default());
        let state =
            State { revision: 0, view: controller.view(), hotkeys: vec![], config_error: None, warnings: vec![] };
        Self {
            engine,
            file: ConfigFile::new(config),
            target,
            controller,
            tracker: Tracker::default(),
            desktop: Desktop::default(),
            hotkeys: Manager::new(WindowsRegistrar::default()),
            sources: BTreeMap::new(),
            disabled: vec![],
            paces: Default::default(),
            watches,
            watched: vec![],
            config_error: None,
            ticks: 0,
            state: Arc::new(Mutex::new(state)),
            notify,
            auto_update,
        }
    }

    fn tick(&mut self) {
        match self.file.poll() {
            Some(Change::Loaded(c)) => {
                self.config_error = None;
                self.auto_update.store(c.global.auto_update.unwrap_or(true), Ordering::Relaxed);
                if self.disabled != c.global.disabled_sources {
                    self.disabled.clone_from(&c.global.disabled_sources);
                    self.engine.disable(&self.disabled);
                }
                self.controller.handle(Event::Config(c));
            }
            Some(Change::Rejected(e)) => self.config_error = Some(e.to_string()),
            None => {}
        }
        let app = self.tracker.update(&mut self.desktop, |a| self.controller.rule(a));
        self.controller.handle(Event::App(app));
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks.is_multiple_of(RETRY_TICKS) && self.hotkeys.has_failures() {
            self.hotkeys.retry();
        }
        self.apply();
    }

    fn hotkey(&mut self, id: i32) {
        self.act(self.hotkeys.action(id));
    }

    fn act(&mut self, a: Option<Action>) {
        if let Some(a) = a {
            self.controller.handle(Event::Action(a));
            self.apply();
        }
    }

    /// Lleva las decisiones al motor y publica el resultado. No hace nada si no hay cambios.
    fn apply(&mut self) {
        let e = self.controller.effective();
        let first = self.ticks <= 1;
        let mut wanted = e.hotkeys.clone();
        let mut warnings = vec![];
        for (a, c) in &e.hotkeys {
            if let Some(ch) = alt_gr_character(*c) {
                wanted.remove(a);
                warnings.push(format!(
                    "{c} no se activa: con tu teclado es AltGr y dejarías de poder escribir «{ch}» ({})",
                    a.description()
                ));
            }
        }
        self.hotkeys.apply(&wanted);
        if self.sources != e.sources {
            for m in self.sources.keys().filter(|m| !e.sources.contains_key(*m)) {
                self.engine.prefer_source(m, None);
            }
            for (m, p) in e.sources.iter().filter(|(m, p)| self.sources.get(*m) != Some(*p)) {
                self.engine.prefer_source(m, Some(p));
            }
            self.sources.clone_from(&e.sources);
        }
        if !e.sources.is_empty() || !self.disabled.is_empty() {
            let (p, s) = (self.engine.providers(), self.engine.all_sensors());
            warnings.extend(source_warnings(&e.sources, &self.disabled, &p, &s));
        }
        let view = self.controller.view();
        (self.target)(view.app.as_ref().map(|a| a.pid));
        let new = State {
            revision: 0,
            view,
            hotkeys: self.hotkeys.status(),
            config_error: self.config_error.clone(),
            warnings,
        };
        let watches: Vec<Watch> = self.watches.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
        let plan = plan(&new.view, e, watches.clone());
        let mut s = lock(&self.state);
        let changed = State { revision: s.revision, ..new.clone() } != *s;
        // El plan también depende de las frecuencias, que no forman parte del estado visible.
        let paces = (e.period, e.category_periods.clone());
        let replan = first || self.paces != paces || self.watched != watches || needs(&new.view) != needs(&s.view);
        if changed {
            *s = State { revision: s.revision + 1, ..new };
        }
        drop(s);
        if let (true, Some(f)) = (changed, &*self.notify.lock().unwrap_or_else(|e| e.into_inner())) {
            f();
        }
        if replan {
            (self.paces, self.watched) = (paces, watches);
            self.engine.set_plan(Some(plan));
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.engine.set_plan(None);
        (self.target)(None);
    }
}

/// Fuentes pedidas que no pueden cumplirse. Mientras una se está detectando no se dice nada.
fn source_warnings(
    wanted: &BTreeMap<String, String>,
    disabled: &[String],
    providers: &[ProviderStatus],
    sensors: &[SensorSnapshot],
) -> Vec<String> {
    let check = |(metric, id): (&String, &String)| {
        let Some(p) = providers.iter().find(|p| p.id == *id) else {
            return Some(format!("la fuente «{id}» de {metric} no existe; se usa la automática"));
        };
        if p.state == ProviderState::Disabled {
            return Some(format!("la fuente «{id}» de {metric} está desactivada; se usa la automática"));
        }
        let ready = matches!(p.state, ProviderState::Active | ProviderState::NotCompatible(_));
        let offers = sensors.iter().any(|s| s.provider == *id && s.sensor.metric == *metric);
        (ready && !offers).then(|| format!("la fuente «{id}» no da {metric} en este equipo; se usa la automática"))
    };
    let unknown = disabled.iter().filter(|id| !providers.iter().any(|p| p.id == **id));
    let unknown = unknown.map(|id| format!("la fuente «{id}» de «disabled_sources» no existe"));
    wanted.iter().filter_map(check).chain(unknown).collect()
}

type Needs<'a> = (bool, bool, bool, bool, &'a [String], &'a [String]);

fn needs(v: &View) -> Needs<'_> {
    let game = v.app.as_ref().is_some_and(|a| a.game.is_some());
    (game, v.visible, v.graphs, v.extra_monitoring, &v.page.metrics, &v.graph_metrics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use framelay_metrics::{DeviceId, Reading, Unit};

    #[test]
    fn a_source_that_cannot_be_used_is_explained() {
        let p = |id: &str, state| ProviderStatus { id: id.into(), state, ..ProviderStatus::blank() };
        let providers = [
            p("a", ProviderState::Active),
            p("b", ProviderState::NotCompatible("sin GPU".into())),
            p("c", ProviderState::Detecting),
            p("d", ProviderState::Disabled),
        ];
        let sensor = Arc::new(framelay_mock::sensor("GPU.Power", Category::Gpu, Unit::None, &DeviceId::new("gpu")));
        let s = [SensorSnapshot { sensor, provider: "a".into(), reading: Reading::Paused, at_ms: None, period_ms: 1 }];
        let ask = |m: &str, id: &str| source_warnings(&BTreeMap::from([(m.into(), id.into())]), &[], &providers, &s);
        assert!(ask("GPU.Power", "a").is_empty());
        assert!(ask("GPU.Power", "c").is_empty(), "todavía no se sabe");
        assert!(ask("GPU.Voltage", "a")[0].contains("no da GPU.Voltage"));
        assert!(ask("GPU.Power", "b")[0].contains("no da GPU.Power"));
        assert!(ask("GPU.Power", "z")[0].contains("no existe"));
        assert!(ask("GPU.Power", "d")[0].contains("desactivada"));
        let off = source_warnings(&BTreeMap::new(), &["a".into(), "z".into()], &providers, &s);
        assert_eq!(off, ["la fuente «z» de «disabled_sources» no existe"]);
    }
}
