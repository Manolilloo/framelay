//! Cada fuente y sus sensores: último valor, caducidad, ritmo e histórico. No crea hilos.

use crate::{Interest, Pace, Plan, ProviderState, SensorSnapshot, effective_period, worker};
use framelay_history::Ring;
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{
    collections::HashMap,
    sync::{Arc, mpsc},
    thread::JoinHandle,
    time::Duration,
};

/// Los grupos más lentos que esto (temperatura y espacio de discos) conservan su ritmo:
/// acelerarlos gasta recursos y puede despertar un disco sin aportar nada.
const SLOW_GROUP: Duration = Duration::from_secs(2);

pub(crate) struct SensorSlot {
    pub(crate) desc: Arc<SensorDescriptor>,
    pub(crate) reading: Reading,
    pub(crate) at: Option<Duration>,
    pub(crate) valid_since: Option<Duration>,
    pub(crate) failures: u32,
    pub(crate) period: Duration,
    pub(crate) paused: bool,
    pub(crate) history: Ring,
    /// Instante del último punto del histórico, que nunca retrocede.
    pub(crate) recorded: u64,
    /// La fuente pone ella misma los puntos del histórico, con su hora.
    pub(crate) dense: bool,
}

impl SensorSlot {
    pub(crate) fn snapshot(&self, provider: &str, now: Duration) -> SensorSnapshot {
        SensorSnapshot {
            sensor: self.desc.clone(),
            provider: provider.to_owned(),
            reading: self.current(now),
            at_ms: self.at.map(|d| d.as_millis() as u64),
            period_ms: self.period.as_millis() as u64,
        }
    }

    pub(crate) fn set(&mut self, reading: Reading, now: Duration) -> bool {
        // Una consulta que ya estaba en curso al pausar no debe reactivar el sensor.
        if self.paused {
            return false;
        }
        match &reading {
            Reading::Valid { value } => {
                self.valid_since.get_or_insert(now);
                self.failures = 0;
                if let (Value::Number(v), false) = (value, self.dense) {
                    self.record(now, *v);
                }
            }
            _ => {
                self.valid_since = None;
                self.failures = self.failures.saturating_add(1);
            }
        }
        self.at = Some(now);
        let changed = self.reading != reading;
        self.reading = reading;
        changed
    }

    pub(crate) fn record(&mut self, at: Duration, v: f64) {
        if !self.paused && v.is_finite() {
            self.recorded = self.recorded.max(at.as_millis() as u64);
            self.history.push(self.recorded, v);
        }
    }

    pub(crate) fn set_pace(&mut self, p: Pace) {
        self.period = p.period;
        if self.paused != p.paused && self.reading != Reading::NotSupported {
            self.reading = if p.paused { Reading::Paused } else { Reading::ProviderNotStarted };
            (self.valid_since, self.at, self.failures) = (None, None, 0);
        }
        self.paused = p.paused;
    }

    /// Aplica la caducidad al leer, sin necesidad de un hilo que repase los sensores.
    pub(crate) fn current(&self, now: Duration) -> Reading {
        if let (Reading::Valid { value }, Some(at)) = (&self.reading, self.at) {
            let age = now.saturating_sub(at);
            if age > stale_after(self.period) {
                return Reading::Stale { last: value.clone(), age_ms: age.as_millis() as u64 };
            }
        }
        self.reading.clone()
    }
}

/// Tres periodos perdidos, con un margen mínimo para sensores muy rápidos.
fn stale_after(period: Duration) -> Duration {
    (period * 3).max(period + Duration::from_secs(1))
}

pub(crate) struct Slot {
    pub(crate) factory: Arc<ProviderFactory>,
    pub(crate) info: Option<ProviderInfo>,
    pub(crate) id: String,
    pub(crate) state: ProviderState,
    /// El usuario no quiere usarla. Su hilo puede tardar un momento en cerrarse.
    pub(crate) disabled: bool,
    pub(crate) generation: u64,
    pub(crate) devices: Vec<DeviceInfo>,
    pub(crate) sensors: Vec<SensorSlot>,
    pub(crate) requested: HashMap<PollGroup, Duration>,
    pub(crate) paces: HashMap<PollGroup, Pace>,
    pub(crate) busy_since: Option<Duration>,
    pub(crate) respawn_at: Option<Duration>,
    pub(crate) commands: Option<mpsc::Sender<worker::Command>>,
    pub(crate) thread: Option<JoinHandle<()>>,
    pub(crate) restarts: u32,
    pub(crate) abandoned: u32,
    pub(crate) polls: u64,
    pub(crate) poll_total: Duration,
    pub(crate) poll_max: Duration,
    pub(crate) failed: u64,
    pub(crate) last_failure: Option<String>,
}

impl Slot {
    pub(crate) fn new(id: String, f: ProviderFactory) -> Self {
        Self {
            factory: Arc::new(f),
            info: None,
            id,
            state: ProviderState::NotStarted,
            disabled: false,
            generation: 0,
            devices: vec![],
            sensors: vec![],
            requested: HashMap::new(),
            paces: HashMap::new(),
            busy_since: None,
            respawn_at: None,
            commands: None,
            thread: None,
            restarts: 0,
            abandoned: 0,
            polls: 0,
            poll_total: Duration::ZERO,
            poll_max: Duration::ZERO,
            failed: 0,
            last_failure: None,
        }
    }

    pub(crate) fn note_failure(&mut self, why: impl Into<String>) {
        self.failed += 1;
        self.last_failure = Some(why.into());
    }

    /// Recalcula el ritmo de cada grupo según los sensores que tiene y el plan vigente.
    pub(crate) fn update_paces(&mut self, plan: Option<&Plan>) {
        let groups = self.info.iter().flat_map(|i| &i.groups);
        self.paces =
            groups.map(|g| (g.group, pace(g, &self.sensors, self.requested.get(&g.group).copied(), plan))).collect();
        for s in &mut self.sensors {
            if let Some(p) = self.paces.get(&s.desc.group) {
                s.set_pace(*p);
            }
        }
    }

    /// Desactivada y ya sin hilo: no queda nada suyo a la vista.
    pub(crate) fn close(&mut self) {
        self.state = ProviderState::Disabled;
        self.respawn_at = None;
        self.sensors.clear();
        self.devices.clear();
    }

    pub(crate) fn mark_all(&mut self, reading: Reading, now: Duration) {
        for s in self.sensors.iter_mut().filter(|s| s.reading != Reading::NotSupported) {
            s.set(reading.clone(), now);
            // Falla la fuente entera: no es un fallo puntual que convenga tolerar.
            s.failures = u32::MAX;
        }
    }
}

fn pace(spec: &GroupSpec, sensors: &[SensorSlot], requested: Option<Duration>, plan: Option<&Plan>) -> Pace {
    let normal = Pace { period: effective_period(spec, requested), paused: false };
    let Some(plan) = plan else { return normal };
    let mut usable =
        sensors.iter().filter(|s| s.desc.group == spec.group && s.reading != Reading::NotSupported).peekable();
    // Un grupo aún sin sensores se consulta igual: puede servir para descubrir dispositivos.
    if usable.peek().is_none() {
        return normal;
    }
    let (mut paused, mut normal, mut every) = (true, false, None::<Duration>);
    for s in usable {
        match plan(&s.desc) {
            Interest::Skip => continue,
            Interest::Default => normal = true,
            Interest::Every(d) => every = Some(every.map_or(d, |e| e.min(d))),
            Interest::Faster(d) => (normal, every) = (true, Some(every.map_or(d, |e| e.min(d)))),
        }
        paused = false;
    }
    // Quien espera el ritmo recomendado no debe ir más lento porque otro pida menos.
    let every = every.map(|e| if normal { e.min(spec.default_period) } else { e });
    let every = every.filter(|_| spec.default_period <= SLOW_GROUP);
    Pace { period: effective_period(spec, requested.or(every)), paused }
}
