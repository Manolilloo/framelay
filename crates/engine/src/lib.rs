//! Motor de telemetría.
//!
//! Cada proveedor vive en su propio hilo. Un supervisor vigila las llamadas y sustituye
//! a los que se bloquean. Los resultados de un hilo abandonado se descartan mediante un
//! número de generación, aunque la llamada termine más tarde.

mod schedule;
mod select;
mod slot;
mod worker;

pub use schedule::{Pace, Schedule, effective_period};
pub use select::{Candidate, Policy, Selector};

use slot::{SensorSlot, Slot};

use framelay_history::Summary;
use framelay_metrics::*;
use framelay_provider_api::*;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Retraso del supervisor que solo se explica porque el equipo ha estado suspendido.
const ASLEEP: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub history_points: usize,
    /// Límite global del histórico. Se reparte entre proveedores.
    pub history_budget_bytes: usize,
    pub backoff_min: Duration,
    pub backoff_max: Duration,
    /// Hilos bloqueados que se toleran por proveedor antes de dejar de sustituirlo.
    pub max_abandoned: u32,
    pub supervisor_tick: Duration,
    /// Milisegundos que se suman al reloj. SOLO PRUEBAS: simula una suspensión del equipo.
    pub skipped_ms: Arc<AtomicU64>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            history_points: 600,
            history_budget_bytes: 16 << 20,
            backoff_min: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
            max_abandoned: 2,
            supervisor_tick: Duration::from_millis(500),
            skipped_ms: Arc::default(),
        }
    }
}

/// Interés de quien muestra los datos por un sensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Interest {
    /// No hace falta. Un grupo sin ningún sensor necesario deja de consultarse.
    Skip,
    /// Al ritmo recomendado por la fuente.
    Default,
    Every(Duration),
    /// Al recomendado o a este, el más rápido de los dos.
    Faster(Duration),
}

pub type Plan = Arc<dyn Fn(&SensorDescriptor) -> Interest + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", content = "reason", rename_all = "snake_case")]
pub enum ProviderState {
    NotStarted,
    Detecting,
    Active,
    Degraded(String),
    Recovering(String),
    NotCompatible(String),
    Unresponsive,
    Stopped,
    /// El usuario no quiere usarla.
    Disabled,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProviderStatus {
    pub id: String,
    pub needs_admin: bool,
    /// Qué aporta, si es una fuente de la que se puede prescindir.
    pub optional: Option<&'static str>,
    #[serde(flatten)]
    pub state: ProviderState,
    pub sensors: usize,
    pub restarts: u32,
    pub abandoned_threads: u32,
    pub polls: u64,
    pub average_poll_ms: f64,
    pub max_poll_ms: f64,
    /// Fallos desde el arranque, aunque ya esté resuelto. Un cambio de hardware no cuenta.
    pub failures: u64,
    pub last_failure: Option<String>,
}

impl ProviderStatus {
    /// Fuente recién creada. Para pruebas de otros módulos.
    pub fn blank() -> Self {
        Self {
            id: String::new(),
            needs_admin: false,
            optional: None,
            state: ProviderState::NotStarted,
            sensors: 0,
            restarts: 0,
            abandoned_threads: 0,
            polls: 0,
            average_poll_ms: 0.0,
            max_poll_ms: 0.0,
            failures: 0,
            last_failure: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SensorSnapshot {
    #[serde(flatten)]
    pub sensor: Arc<SensorDescriptor>,
    pub provider: String,
    #[serde(flatten)]
    pub reading: Reading,
    /// Milisegundos desde el arranque del motor (reloj monotónico).
    pub at_ms: Option<u64>,
    pub period_ms: u64,
}

pub(crate) struct Shared {
    epoch: Instant,
    cfg: EngineConfig,
    slots: Mutex<Vec<Slot>>,
    selector: Mutex<Selector>,
    /// Se bloquea siempre después de `slots`.
    plan: Mutex<Option<Plan>>,
    revision: AtomicU64,
}

impl Shared {
    pub(crate) fn now(&self) -> Duration {
        self.epoch.elapsed() + Duration::from_millis(self.cfg.skipped_ms.load(Ordering::Relaxed))
    }

    pub(crate) fn slots(&self) -> MutexGuard<'_, Vec<Slot>> {
        // Bajo este cerrojo no se ejecuta código de proveedores; si algo entró en pánico
        // los datos siguen siendo coherentes y conviene continuar.
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn plan(&self) -> Option<Plan> {
        self.plan.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn bump(&self) {
        self.revision.fetch_add(1, Ordering::Relaxed);
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    supervisor: Option<(mpsc::Sender<()>, JoinHandle<()>)>,
}

impl Engine {
    /// `providers`: identificador y fábrica de cada fuente.
    pub fn new(cfg: EngineConfig, providers: Vec<(String, ProviderFactory)>) -> Self {
        let slots = providers.into_iter().map(|(id, f)| Slot::new(id, f)).collect();
        let shared = Shared {
            epoch: Instant::now(),
            cfg,
            slots: Mutex::new(slots),
            selector: Mutex::default(),
            plan: Mutex::default(),
            revision: Default::default(),
        };
        Self { shared: Arc::new(shared), supervisor: None }
    }

    pub fn start(&mut self) {
        if self.supervisor.is_some() {
            return;
        }
        let n = self.shared.slots().len();
        for i in 0..n {
            worker::spawn(&self.shared, i);
        }
        let (tx, rx) = mpsc::channel();
        let shared = self.shared.clone();
        let handle = std::thread::Builder::new()
            .name("framelay-supervisor".into())
            .spawn(move || {
                let mut last = shared.now();
                while rx.recv_timeout(shared.cfg.supervisor_tick) == Err(mpsc::RecvTimeoutError::Timeout) {
                    let now = shared.now();
                    // Nadie ha mirado en mucho tiempo: el equipo ha estado suspendido. Lo que se
                    // estaba consultando no se ha colgado; su plazo empieza ahora.
                    if now.saturating_sub(last) > shared.cfg.supervisor_tick + ASLEEP {
                        for s in shared.slots().iter_mut().filter(|s| s.busy_since.is_some()) {
                            s.busy_since = Some(now);
                        }
                    }
                    last = now;
                    worker::supervise(&shared);
                }
            })
            .expect("no se pudo crear el hilo supervisor");
        self.supervisor = Some((tx, handle));
    }

    /// Para todo. Espera como máximo `timeout`; un proveedor bloqueado no impide cerrar.
    /// Devuelve los proveedores que no terminaron a tiempo.
    pub fn stop(&mut self, timeout: Duration) -> Vec<String> {
        if let Some((tx, h)) = self.supervisor.take() {
            drop(tx);
            let _ = h.join();
        }
        let threads: Vec<_> = {
            let mut slots = self.shared.slots();
            slots
                .iter_mut()
                .filter_map(|s| {
                    s.respawn_at = None;
                    if let Some(c) = s.commands.take() {
                        let _ = c.send(worker::Command::Stop);
                    }
                    s.thread.take().map(|t| (s.id.clone(), t))
                })
                .collect()
        };
        let deadline = Instant::now() + timeout;
        while threads.iter().any(|(_, t)| !t.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut late = vec![];
        for (id, t) in threads {
            if t.is_finished() {
                let _ = t.join();
            } else {
                late.push(id);
            }
        }
        let now = self.shared.now();
        for s in self.shared.slots().iter_mut() {
            s.generation += 1;
            s.sensors.iter_mut().for_each(|x| x.paused = false);
            s.mark_all(Reading::ProviderNotStarted, now);
            if !matches!(s.state, ProviderState::NotCompatible(_) | ProviderState::Disabled) {
                s.state = ProviderState::Stopped;
            }
        }
        late
    }

    /// Deja de usar estas fuentes y vuelve a usar las demás. Antes de `start`, no llegan a abrirse.
    pub fn disable(&self, ids: &[String]) {
        let mut wake = vec![];
        for (i, s) in self.shared.slots().iter_mut().enumerate() {
            let off = ids.contains(&s.id);
            if std::mem::replace(&mut s.disabled, off) == off {
                continue;
            }
            // Un hilo en marcha se cierra solo, con calma, y al acabar lo anota.
            let running = s.thread.as_ref().is_some_and(|t| !t.is_finished());
            if off && running {
                s.commands.iter().for_each(|c| drop(c.send(worker::Command::Stop)));
            } else if off {
                s.close();
            } else if !running && self.supervisor.is_some() {
                wake.push(i);
            }
        }
        wake.into_iter().for_each(|i| worker::spawn(&self.shared, i));
        self.shared.bump();
    }

    /// Cambia la frecuencia de un grupo. Devuelve el periodo que se aplicará de verdad.
    pub fn set_period(&self, provider: &str, group: PollGroup, period: Duration) -> Option<Duration> {
        let mut slots = self.shared.slots();
        let s = slots.iter_mut().find(|s| s.id == provider)?;
        s.info.as_ref()?.groups.iter().find(|g| g.group == group)?;
        s.requested.insert(group, period);
        s.update_paces(self.shared.plan().as_ref());
        let real = s.paces.get(&group)?.period;
        if let Some(c) = &s.commands {
            let _ = c.send(worker::Command::Reconfigure);
        }
        Some(real)
    }

    /// Limita las consultas a lo necesario. Sin plan se consulta todo.
    /// También se aplica a los dispositivos que aparezcan más tarde.
    pub fn set_plan(&self, plan: Option<Plan>) {
        let mut slots = self.shared.slots();
        self.shared.plan.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&plan);
        for s in slots.iter_mut() {
            let before = s.paces.clone();
            s.update_paces(plan.as_ref());
            if let (true, Some(c)) = (s.paces != before, &s.commands) {
                let _ = c.send(worker::Command::Reconfigure);
            }
        }
        self.shared.bump();
    }

    pub fn prefer_source(&self, metric: &str, provider: Option<&str>) {
        self.shared.selector.lock().unwrap_or_else(|e| e.into_inner()).prefer(metric, provider);
    }

    /// Aumenta solo cuando cambia algún valor: permite no redibujar si no hay novedades.
    pub fn revision(&self) -> u64 {
        self.shared.revision.load(Ordering::Relaxed)
    }

    pub fn providers(&self) -> Vec<ProviderStatus> {
        let slots = self.shared.slots();
        slots
            .iter()
            .map(|s| ProviderStatus {
                id: s.id.clone(),
                needs_admin: s.info.as_ref().is_some_and(|i| i.needs_admin),
                optional: s.info.as_ref().and_then(|i| i.optional),
                state: s.state.clone(),
                sensors: s.sensors.len(),
                restarts: s.restarts,
                abandoned_threads: s.abandoned,
                polls: s.polls,
                average_poll_ms: if s.polls == 0 { 0.0 } else { s.poll_total.as_secs_f64() * 1e3 / s.polls as f64 },
                max_poll_ms: s.poll_max.as_secs_f64() * 1e3,
                failures: s.failed,
                last_failure: s.last_failure.clone(),
            })
            .collect()
    }

    /// Dispositivos unificados: uno por identidad física, con el nombre de la mejor fuente.
    pub fn devices(&self) -> Vec<DeviceInfo> {
        let slots = self.shared.slots();
        let mut order: Vec<_> = slots.iter().collect();
        order.sort_by_key(|s| std::cmp::Reverse(s.info.as_ref().map_or(0, |i| i.priority)));
        let mut out: BTreeMap<DeviceId, DeviceInfo> = BTreeMap::new();
        for d in order.iter().flat_map(|s| &s.devices) {
            let e = out.entry(d.id.clone()).or_insert_with(|| d.clone());
            if e.name.is_empty() {
                e.name.clone_from(&d.name);
            }
            e.rank = e.rank.max(d.rank);
            if e.vendor.is_none() {
                e.vendor.clone_from(&d.vendor);
            }
            for p in &d.properties {
                if !e.properties.iter().any(|(k, _)| *k == p.0) {
                    e.properties.push(p.clone());
                }
            }
        }
        let mut v: Vec<_> = out.into_values().collect();
        v.sort_by(|a, b| (a.category, &a.id).cmp(&(b.category, &b.id)));
        v
    }

    /// Todos los sensores de todas las fuentes, sin deduplicar. Para diagnóstico.
    pub fn all_sensors(&self) -> Vec<SensorSnapshot> {
        let now = self.shared.now();
        let slots = self.shared.slots();
        slots.iter().flat_map(|s| s.sensors.iter().map(move |x| x.snapshot(&s.id, now))).collect()
    }

    /// Una entrada por dispositivo y métrica, con la fuente elegida identificada.
    pub fn snapshot(&self) -> Vec<SensorSnapshot> {
        let now = self.shared.now();
        let slots = self.shared.slots();
        type Key<'a> = (Category, &'a DeviceId, &'a str);
        let mut groups: BTreeMap<Key<'_>, Vec<(&Slot, &SensorSlot)>> = BTreeMap::new();
        for s in slots.iter() {
            for x in &s.sensors {
                groups.entry((x.desc.category, &x.desc.device, &x.desc.metric)).or_default().push((s, x));
            }
        }
        let mut sel = self.shared.selector.lock().unwrap_or_else(|e| e.into_inner());
        groups
            .into_iter()
            .filter_map(|((_, dev, metric), v)| {
                let readings: Vec<_> = v.iter().map(|(_, x)| x.current(now)).collect();
                let cands: Vec<_> = v
                    .iter()
                    .zip(&readings)
                    .map(|((s, x), r)| Candidate {
                        provider: &s.id,
                        priority: s.info.as_ref().map_or(0, |i| i.priority),
                        reading: r,
                        consecutive_failures: x.failures,
                        valid_since: x.valid_since,
                    })
                    .collect();
                let i = sel.choose(dev, metric, &cands, now)?;
                Some(v[i].1.snapshot(&v[i].0.id, now))
            })
            .collect()
    }

    /// Puntos (antigüedad en ms, valor) del periodo pedido, del más antiguo al más reciente.
    /// Puntos [antigüedad, valor] respecto a `now`, en ms desde el arranque.
    pub fn history(
        &self,
        provider: &str,
        device: &DeviceId,
        metric: &str,
        window: Duration,
        now: u64,
    ) -> Vec<(u32, f32)> {
        let now = now as u32;
        let slots = self.shared.slots();
        let s = slots.iter().find(|s| s.id == provider);
        let x = s.and_then(|s| s.sensors.iter().find(|x| x.desc.device == *device && x.desc.metric == metric));
        // Un punto anotado después de `now` cuenta como recién llegado.
        let age = |t: u32| if now.wrapping_sub(t) > u32::MAX / 2 { 0 } else { now.wrapping_sub(t) };
        let points = x.into_iter().flat_map(|x| x.history.iter()).map(|(t, v)| (age(t), v));
        points.filter(|(age, _)| *age as u128 <= window.as_millis()).collect()
    }

    /// Milisegundos desde el arranque del motor.
    pub fn now_ms(&self) -> u64 {
        self.shared.now().as_millis() as u64
    }

    pub fn summary(&self, provider: &str, device: &DeviceId, metric: &str, window: Duration) -> Option<Summary> {
        let now = self.shared.now().as_millis() as u64;
        let slots = self.shared.slots();
        let s = slots.iter().find(|s| s.id == provider)?;
        let x = s.sensors.iter().find(|x| x.desc.device == *device && x.desc.metric == metric)?;
        x.history.summary(now, window.as_millis().min(u32::MAX as u128) as u32)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop(Duration::from_secs(2));
    }
}
