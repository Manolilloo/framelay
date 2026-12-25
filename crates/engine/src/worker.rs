//! Hilo de cada proveedor y supervisor de llamadas bloqueadas.

use crate::{Pace, ProviderState, Schedule, SensorSlot, Shared, Slot};
use framelay_history::Ring;
use framelay_metrics::Reading;
use framelay_provider_api::*;
use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, mpsc},
    time::Duration,
};

pub(crate) enum Command {
    Stop,
    Reconfigure,
}

/// El hilo ya no es el titular del proveedor: debe terminar sin publicar nada.
struct Superseded;

struct Worker {
    shared: Arc<Shared>,
    index: usize,
    generation: u64,
    commands: mpsc::Receiver<Command>,
}

enum Outcome {
    Finished,
    Restart { error: ProviderError, was_active: bool },
}

pub(crate) fn spawn(shared: &Arc<Shared>, index: usize) {
    let (tx, rx) = mpsc::channel();
    let mut slots = shared.slots();
    let slot = &mut slots[index];
    if slot.disabled {
        return slot.close();
    }
    slot.generation += 1;
    slot.busy_since = None;
    slot.respawn_at = None;
    let w = Worker { shared: shared.clone(), index, generation: slot.generation, commands: rx };
    let factory = slot.factory.clone();
    match std::thread::Builder::new().name(format!("framelay-{}", slot.id)).spawn(move || w.run(&factory)) {
        Ok(h) => {
            slot.commands = Some(tx);
            slot.thread = Some(h);
        }
        Err(e) => {
            slot.state = ProviderState::Recovering(format!("no se pudo crear el hilo: {e}"));
            slot.respawn_at = Some(shared.now() + shared.cfg.backoff_max);
        }
    }
}

/// Detecta llamadas que superan su límite y sustituye el hilo cuando toca.
pub(crate) fn supervise(shared: &Arc<Shared>) {
    let now = shared.now();
    let mut respawn = vec![];
    {
        let mut slots = shared.slots();
        for (i, s) in slots.iter_mut().enumerate() {
            let limit = s.info.as_ref().map_or(Duration::from_secs(10), |x| x.call_timeout);
            if s.busy_since.is_some_and(|b| now.saturating_sub(b) > limit) {
                // No se puede matar un hilo dentro de una DLL ajena sin riesgo: se abandona.
                s.generation += 1;
                s.busy_since = None;
                s.commands = None;
                s.thread = None;
                s.abandoned += 1;
                s.restarts += 1;
                s.state = ProviderState::Unresponsive;
                s.note_failure("una llamada no ha respondido a tiempo");
                s.mark_all(Reading::TemporaryFailure, now);
                s.respawn_at =
                    (s.abandoned <= shared.cfg.max_abandoned).then(|| now + backoff(&shared.cfg, s.abandoned));
                if s.disabled {
                    s.close();
                }
                shared.bump();
            } else if s.respawn_at.is_some_and(|t| now >= t) {
                respawn.push(i);
            }
        }
    }
    for i in respawn {
        spawn(shared, i);
    }
}

fn pace_of(s: &Slot, g: &GroupSpec) -> Pace {
    s.paces.get(&g.group).copied().unwrap_or(Pace { period: g.default_period, paused: false })
}

fn backoff(cfg: &crate::EngineConfig, attempt: u32) -> Duration {
    cfg.backoff_min.saturating_mul(1 << attempt.saturating_sub(1).min(16)).min(cfg.backoff_max)
}

impl Worker {
    fn run(self, factory: &ProviderFactory) {
        let mut attempt = 0u32;
        loop {
            let began = self.shared.now();
            // La instancia nace y muere en este hilo.
            let outcome = {
                let Ok(created) = self.guarded(|| Ok(factory())) else { return self.orphan_exit() };
                match created {
                    Ok(mut p) => {
                        let Ok(o) = self.session(p.as_mut()) else {
                            // Hilo ya sustituido: libera recursos aunque nadie lo espere.
                            let _ = catch_unwind(AssertUnwindSafe(|| p.stop()));
                            return self.orphan_exit();
                        };
                        // También `stop` puede colgarse, así que va vigilado.
                        let stopped = self.guarded(|| {
                            p.stop();
                            Ok(())
                        });
                        if stopped.is_err() {
                            return self.orphan_exit();
                        }
                        o
                    }
                    Err(error) => Outcome::Restart { error, was_active: false },
                }
            };
            let Outcome::Restart { error, was_active } = outcome else { return self.finished() };
            let topology = error == ProviderError::TopologyChanged;
            // Solo una sesión larga demuestra estabilidad; así un fallo repetido espera cada vez más.
            let stable = was_active && self.shared.now().saturating_sub(began) >= self.shared.cfg.backoff_max;
            attempt = if topology || stable { 1 } else { attempt + 1 };
            let reading = match error {
                ProviderError::DeviceLost(_) => Reading::DeviceDisconnected,
                _ => Reading::TemporaryFailure,
            };
            let kept = self.with_slot(|s, now| {
                s.state = ProviderState::Recovering(error.to_string());
                if !topology {
                    s.restarts += 1;
                    s.note_failure(error.to_string());
                    s.mark_all(reading, now);
                }
            });
            if kept.is_err() {
                return;
            }
            if self.sleep(backoff(&self.shared.cfg, attempt)) {
                return self.finished();
            }
        }
    }

    /// Cierre normal: por falta de compatibilidad, al parar el motor o porque el usuario la desactiva.
    fn finished(&self) {
        let _ = self.with_slot(|s, now| {
            if s.disabled {
                s.close();
                self.shared.bump();
            } else if !matches!(s.state, ProviderState::NotCompatible(_)) {
                // Se volvió a activar mientras se cerraba. Si es el motor quien para, nadie lo mira.
                s.respawn_at = Some(now);
            }
        });
    }

    /// Espera atendiendo solo a la orden de parar. Devuelve `true` si hay que terminar.
    fn sleep(&self, wait: Duration) -> bool {
        let end = self.shared.now() + wait;
        loop {
            let left = end.saturating_sub(self.shared.now());
            match self.commands.recv_timeout(left) {
                Ok(Command::Reconfigure) => continue,
                Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return true,
                Err(mpsc::RecvTimeoutError::Timeout) => return false,
            }
        }
    }

    fn session(&self, p: &mut dyn Provider) -> Result<Outcome, Superseded> {
        let info = p.info();
        self.with_slot(|s, _| {
            s.state = ProviderState::Detecting;
            s.info = Some(info.clone());
        })?;
        let failed = |error| Ok(Outcome::Restart { error, was_active: false });
        match self.guarded(|| Ok(p.probe()))? {
            Ok(Compatibility::Compatible) => {}
            Ok(Compatibility::NotCompatible(why)) => {
                self.with_slot(|s, _| {
                    s.state = ProviderState::NotCompatible(why);
                    s.sensors.clear();
                    s.devices.clear();
                })?;
                return Ok(Outcome::Finished);
            }
            Err(e) => return failed(e),
        }
        let found = match self.guarded(|| p.start())? {
            Ok(d) => d,
            Err(e) => return failed(e),
        };
        let mut schedule = self.install(&info, found)?;
        let mut sink = SampleSink::default();
        let mut errors = 0u32;
        let mut active = schedule.idle();
        loop {
            while let Some(group) = schedule.due(self.shared.now()) {
                sink.clear();
                let begin = self.shared.now();
                let result = self.guarded(|| p.poll(group, &mut sink))?;
                let end = self.shared.now();
                let took = end.saturating_sub(begin);
                self.with_slot(|s, now| {
                    s.polls += 1;
                    s.poll_total += took;
                    s.poll_max = s.poll_max.max(took);
                    let mut changed = false;
                    for (i, age, v) in sink.drain_past() {
                        if let Some(x) = s.sensors.get_mut(i.0 as usize) {
                            x.dense = true;
                            x.record(now.saturating_sub(age), v);
                        }
                    }
                    // Lo leído antes de un error parcial sigue siendo válido.
                    for (i, r) in sink.drain() {
                        if let Some(x) = s.sensors.get_mut(i.0 as usize) {
                            changed |= x.set(r, now);
                        }
                    }
                    if changed {
                        self.shared.bump();
                    }
                })?;
                match result {
                    Ok(()) => {
                        if errors > 0 || !active {
                            self.with_slot(|s, _| s.state = ProviderState::Active)?;
                        }
                        active = true;
                        errors = 0;
                    }
                    Err(ProviderError::Transient(m)) => {
                        errors += 1;
                        self.with_slot(|s, now| {
                            s.state = ProviderState::Degraded(m.clone());
                            s.note_failure(m.clone());
                            for x in s.sensors.iter_mut().filter(|x| {
                                x.desc.group == group && x.reading != Reading::NotSupported && x.at < Some(begin)
                            }) {
                                x.set(Reading::TemporaryFailure, now);
                            }
                            self.shared.bump();
                        })?;
                        if errors >= 5 {
                            return Ok(Outcome::Restart { error: ProviderError::Fatal(m), was_active: active });
                        }
                    }
                    Err(error) => return Ok(Outcome::Restart { error, was_active: active }),
                }
                schedule.done(group, self.shared.now());
                match self.commands.try_recv() {
                    Ok(Command::Reconfigure) => self.reconfigure(&mut schedule)?,
                    Ok(Command::Stop) | Err(mpsc::TryRecvError::Disconnected) => return Ok(Outcome::Finished),
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
            match self.commands.recv_timeout(schedule.wait(self.shared.now())) {
                Ok(Command::Reconfigure) => self.reconfigure(&mut schedule)?,
                Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(Outcome::Finished),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn reconfigure(&self, schedule: &mut Schedule) -> Result<(), Superseded> {
        self.with_slot(|s, now| schedule.reconfigure(now, |g| pace_of(s, g)))
    }

    /// Publica el inventario conservando el histórico de los sensores que ya existían.
    fn install(&self, info: &ProviderInfo, found: Discovery) -> Result<Schedule, Superseded> {
        let cfg = &self.shared.cfg;
        let mut slots = self.shared.slots();
        let providers = slots.len().max(1);
        let s = self.owned(&mut slots)?;
        let budget = cfg.history_budget_bytes / providers / 8;
        let share = budget / found.sensors.len().max(1);
        let long: HashMap<_, _> = found.long.into_iter().map(|(i, n)| (i.0 as usize, n)).collect();
        let mut old: Vec<_> = std::mem::take(&mut s.sensors);
        let sensors = found
            .sensors
            .into_iter()
            .enumerate()
            .map(|(i, (d, reading))| {
                let points = long.get(&i).copied().unwrap_or(cfg.history_points).min(share);
                let prev = old.iter().position(|o| o.desc.metric == d.metric && o.desc.device == d.device);
                SensorSlot {
                    period: Duration::ZERO,
                    paused: false,
                    history: prev.map_or_else(|| Ring::new(points), |i| old.swap_remove(i).history),
                    desc: Arc::new(d),
                    reading,
                    at: None,
                    valid_since: None,
                    failures: 0,
                    recorded: 0,
                    dense: false,
                }
            })
            .collect();
        s.sensors = sensors;
        s.devices = found.devices;
        s.update_paces(self.shared.plan().as_ref());
        let schedule = Schedule::new(&info.groups, self.shared.now(), |g| pace_of(s, g));
        if schedule.idle() {
            s.state = ProviderState::Active;
        }
        self.shared.bump();
        Ok(schedule)
    }

    fn owned<'a>(&self, slots: &'a mut [Slot]) -> Result<&'a mut Slot, Superseded> {
        let s = &mut slots[self.index];
        if s.generation == self.generation { Ok(s) } else { Err(Superseded) }
    }

    fn with_slot<T>(&self, f: impl FnOnce(&mut Slot, Duration) -> T) -> Result<T, Superseded> {
        let now = self.shared.now();
        let mut slots = self.shared.slots();
        Ok(f(self.owned(&mut slots)?, now))
    }

    /// Ejecuta código del proveedor con vigilancia de tiempo y captura de pánicos.
    fn guarded<T>(&self, f: impl FnOnce() -> Result<T, ProviderError>) -> Result<Result<T, ProviderError>, Superseded> {
        self.with_slot(|s, now| s.busy_since = Some(now))?;
        let r = catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|p| {
            let m = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned());
            Err(ProviderError::Fatal(format!("pánico: {}", m.unwrap_or_default())))
        });
        self.with_slot(|s, _| s.busy_since = None)?;
        Ok(r)
    }

    /// Un hilo abandonado que por fin termina deja de contar como bloqueado.
    fn orphan_exit(&self) {
        let mut slots = self.shared.slots();
        let s = &mut slots[self.index];
        s.abandoned = s.abandoned.saturating_sub(1);
        if s.state == ProviderState::Unresponsive && s.respawn_at.is_none() && s.commands.is_none() {
            s.respawn_at = Some(self.shared.now() + self.shared.cfg.backoff_min);
        }
    }
}
