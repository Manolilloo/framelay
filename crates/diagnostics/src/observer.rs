//! Compara dos momentos y dice qué merece quedar registrado. Lógica pura.

use crate::{Entry, Level, Usage};
use framelay_engine::{Engine, ProviderState, ProviderStatus, SensorSnapshot};
use framelay_metrics::{Category, DeviceId, DeviceInfo, Reading};
use framelay_runtime::{OverlayStatus, State, Visibility};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const FIRST_USAGE: Duration = Duration::from_secs(60);
const USAGE_EVERY: Duration = Duration::from_secs(600);

/// Métricas de una fuente, por nombre.
#[derive(Clone, Debug, Default, PartialEq)]
struct Health {
    available: BTreeSet<String>,
    unsupported: BTreeSet<String>,
    failing: BTreeSet<String>,
}

/// `CPU.Usage.Thread.12` pasa a `CPU.Usage.Thread.*`: con 32 hilos no hacen falta 32 nombres.
fn family(metric: &str) -> String {
    let number = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    metric.split('.').map(|p| if number(p) { "*" } else { p }).collect::<Vec<_>>().join(".")
}

/// Lo que se sabe en un instante.
#[derive(Clone)]
pub struct Facts {
    providers: Vec<ProviderStatus>,
    devices: Vec<DeviceInfo>,
    health: BTreeMap<String, Health>,
    state: State,
    visibility: Visibility,
    overlay: Option<OverlayStatus>,
}

impl Facts {
    pub fn collect(e: &Engine, state: State, visibility: Visibility, overlay: Option<OverlayStatus>) -> Self {
        Self { overlay, ..Self::new(e.providers(), e.devices(), &e.all_sensors(), state, visibility) }
    }

    fn new(
        providers: Vec<ProviderStatus>,
        devices: Vec<DeviceInfo>,
        sensors: &[SensorSnapshot],
        state: State,
        visibility: Visibility,
    ) -> Self {
        let mut health = BTreeMap::<String, Health>::new();
        for s in sensors {
            let h = health.entry(s.provider.clone()).or_default();
            let name = family(&s.sensor.metric);
            match s.reading {
                Reading::NotSupported => h.unsupported.insert(name),
                Reading::TemporaryFailure | Reading::DeviceDisconnected | Reading::Stale { .. } => {
                    h.failing.insert(name.clone());
                    h.available.insert(name)
                }
                _ => h.available.insert(name),
            };
        }
        Self { providers, devices, health, state, visibility, overlay: None }
    }
}

#[derive(Default)]
pub struct Observer {
    last: Option<Facts>,
    /// Último estado registrado de cada fuente y sus reinicios.
    providers: BTreeMap<String, (ProviderState, u32)>,
    /// Lo que se ha dicho que falla en cada fuente, hasta que se arregla.
    failing: BTreeMap<String, BTreeSet<String>>,
    /// Métricas ya anotadas de cada fuente: disponibles y no compatibles.
    offered: BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)>,
    /// Fallos de cada fuente ya anotados.
    failures: BTreeMap<String, u64>,
    /// El identificador de un disco o una red reconoce el equipo: se numeran.
    alias: BTreeMap<DeviceId, String>,
    next_usage: Option<Duration>,
}

fn info(event: &'static str) -> Entry {
    Entry::new(Level::Info, event)
}

fn warn(event: &'static str) -> Entry {
    Entry::new(Level::Warn, event)
}

impl Observer {
    fn alias(&mut self, d: &DeviceInfo) -> String {
        let kind = match d.category {
            Category::Storage => "disk",
            Category::Network => "net",
            _ => return d.id.0.clone(),
        };
        let n = self.alias.values().filter(|a| a.starts_with(kind)).count() + 1;
        self.alias.entry(d.id.clone()).or_insert_with(|| format!("{kind}:{n}")).clone()
    }

    pub fn update(&mut self, f: Facts) -> Vec<Entry> {
        let mut out = vec![];
        self.sources(&f, &mut out);
        let before = self.last.take();
        let old = before.as_ref();
        for d in &f.devices {
            if !old.is_some_and(|o| o.devices.iter().any(|x| x.id == d.id)) {
                let id = self.alias(d);
                out.push(info("device_added").with("id", id).with("kind", d.category).with("name", &d.name));
            }
        }
        for d in old.iter().flat_map(|o| &o.devices).filter(|d| !f.devices.iter().any(|x| x.id == d.id)) {
            out.push(warn("device_removed").with("id", self.alias(d)).with("name", &d.name));
        }
        let (s, before) = (&f.state, old.map(|o| &o.state));
        // De una aplicación que no es un juego solo se registra que lo es: el resto es vida privada.
        let game = |s: &State| s.view.app.as_ref().filter(|a| a.game.is_some()).map(|a| (a.exe.clone(), a.game));
        let (now, was) = (game(s), before.and_then(game));
        if now != was {
            out.push(match now {
                Some((exe, why)) => info("game_detected").with("exe", exe).with("reason", why),
                None => info("game_closed"),
            });
        }
        if before.is_none_or(|b| b.view.profile != s.view.profile) {
            out.push(info("profile").with("name", &s.view.profile).with("manual", s.view.manual_profile));
        }
        if before.is_none_or(|b| b.view.visible != s.view.visible) {
            out.push(info("overlay_requested").with("visible", s.view.visible));
        }
        for h in &s.hotkeys {
            if !before.is_some_and(|b| b.hotkeys.contains(h)) {
                let e = if h.problem.is_some() { warn("hotkey") } else { info("hotkey") };
                out.push(e.with("action", h.action).with("chord", &h.chord).with("problem", &h.problem));
            }
        }
        if before.and_then(|b| b.config_error.as_ref()) != s.config_error.as_ref() {
            out.push(match &s.config_error {
                Some(m) => warn("config_rejected").with("reason", m),
                None => info("config_fixed"),
            });
        }
        for w in s.warnings.iter().filter(|w| !before.is_some_and(|b| b.warnings.contains(w))) {
            out.push(warn("config_warning").with("reason", w));
        }
        if old.map_or(Visibility::Unknown, |o| o.visibility.clone()) != f.visibility {
            let e = if matches!(f.visibility, Visibility::Blocked { .. }) { warn } else { info };
            out.push(e("overlay_visibility").with("result", &f.visibility));
        }
        let drawn = old.and_then(|o| o.overlay.as_ref());
        if drawn != f.overlay.as_ref() {
            out.push(match &f.overlay {
                Some(o) if o.error.is_some() => warn("overlay").with("status", o),
                Some(o) => info("overlay").with("status", o),
                None => warn("overlay_gone"),
            });
        }
        self.last = Some(f);
        out
    }

    fn sources(&mut self, f: &Facts, out: &mut Vec<Entry>) {
        for p in &f.providers {
            // Estados de paso: solo interesa en qué acaban.
            if matches!(p.state, ProviderState::NotStarted | ProviderState::Detecting) {
                continue;
            }
            let h = f.health.get(&p.id).cloned().unwrap_or_default();
            let last = self.providers.get(&p.id);
            // El mismo fallo repetido se anota al duplicarse el número de intentos.
            let again = last.is_some_and(|l| l.1 != p.restarts && p.restarts.is_power_of_two());
            if last.is_none_or(|l| l.0 != p.state) || again {
                let level = match p.state {
                    ProviderState::Unresponsive => Level::Error,
                    ProviderState::Degraded(_) | ProviderState::Recovering(_) => Level::Warn,
                    _ => Level::Info,
                };
                let e = Entry::new(level, "provider").with("id", &p.id).with("status", &p.state);
                out.push(e.with("sensors", p.sensors).with("restarts", p.restarts));
                self.providers.insert(p.id.clone(), (p.state.clone(), p.restarts));
                // El motivo ya va en esa línea.
                if level != Level::Info {
                    self.failures.insert(p.id.clone(), p.failures);
                }
            }
            // Un fallo que se arregla solo entre dos miradas también cuenta; repetido, cada vez menos.
            let told = self.failures.get(&p.id).copied().unwrap_or(0);
            if p.failures > told && (told == 0 || p.failures.ilog2() > told.ilog2()) {
                let e = warn("provider_failures").with("id", &p.id).with("total", p.failures);
                out.push(e.with("last", &p.last_failure));
                self.failures.insert(p.id.clone(), p.failures);
            }
            // Si falla la fuente entera ya se ha dicho arriba.
            if p.state == ProviderState::Active {
                let offered = (h.available, h.unsupported);
                if self.offered.get(&p.id) != Some(&offered) {
                    let e = info("sensors").with("provider", &p.id);
                    out.push(e.with("available", &offered.0).with("not_supported", &offered.1));
                    self.offered.insert(p.id.clone(), offered);
                }
                let told = self.failing.entry(p.id.clone()).or_default();
                if h.failing.is_empty() && !told.is_empty() {
                    out.push(info("read_errors_solved").with("provider", &p.id));
                    told.clear();
                } else if !h.failing.is_subset(told) {
                    out.push(warn("read_errors").with("provider", &p.id).with("metrics", &h.failing));
                    told.extend(h.failing);
                }
            }
        }
    }

    /// Consumo y tiempos cada diez minutos: permite ver una fuga tras horas de uso.
    pub fn usage(&mut self, up: Duration, read: impl FnOnce() -> Usage) -> Option<Entry> {
        let next = *self.next_usage.get_or_insert(FIRST_USAGE);
        if up < next {
            return None;
        }
        self.next_usage = Some(up + USAGE_EVERY);
        let times: BTreeMap<_, _> = self
            .last
            .iter()
            .flat_map(|f| &f.providers)
            .filter(|p| p.polls > 0)
            .map(|p| {
                let ms = |v: f64| (v * 1000.0).round() / 1000.0;
                (&p.id, json!({ "polls": p.polls, "average_ms": ms(p.average_poll_ms), "max_ms": ms(p.max_poll_ms) }))
            })
            .collect();
        let e = info("usage").with("up_seconds", up.as_secs()).with("process", read()).with("providers", times);
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use framelay_runtime::{AppView, Controller};

    fn provider(id: &str, state: ProviderState, restarts: u32) -> ProviderStatus {
        ProviderStatus { id: id.into(), state, restarts, sensors: 3, polls: 1, ..ProviderStatus::blank() }
    }

    fn state() -> State {
        let view = Controller::new(Default::default()).view();
        State { revision: 0, view, hotkeys: vec![], config_error: None, warnings: vec![] }
    }

    fn facts(p: Vec<ProviderStatus>, s: State) -> Facts {
        Facts::new(p, vec![], &[], s, Visibility::Unknown)
    }

    fn events(v: &[Entry]) -> Vec<&'static str> {
        v.iter().map(|e| e.event).collect()
    }

    #[test]
    fn only_changes_are_logged_and_a_repeated_failure_fades_out() {
        let mut o = Observer::default();
        let fail = || ProviderState::Recovering("sin auxiliar".into());
        assert_eq!(
            events(&o.update(facts(vec![provider("a", ProviderState::Detecting, 0)], state()))),
            ["profile", "overlay_requested"]
        );
        let mut n = 0;
        for r in 1..=1000 {
            // Entre intentos la fuente pasa por «detectando».
            n += o.update(facts(vec![provider("a", ProviderState::Detecting, r)], state())).len();
            n += o.update(facts(vec![provider("a", fail(), r)], state())).len();
        }
        assert_eq!(n, 10, "1, 2, 4… 512");
        let e = o.update(facts(vec![provider("a", ProviderState::Active, 1000)], state()));
        assert_eq!((events(&e), e[0].level), (vec!["provider", "sensors"], Level::Info));
        assert!(o.update(facts(vec![provider("a", ProviderState::Active, 1000)], state())).is_empty());
    }

    #[test]
    fn games_are_named_but_other_applications_are_not() {
        let with = |exe: &str, game| {
            let mut s = state();
            s.view.app = Some(AppView { pid: 1, exe: exe.into(), game, foreground: true });
            s
        };
        let mut o = Observer::default();
        let mut all = o.update(facts(vec![], with("diario-secreto.exe", None)));
        all.extend(o.update(facts(vec![], with("juego.exe", Some(framelay_runtime::Evidence::Profile)))));
        all.extend(o.update(facts(vec![], with("banco.exe", None))));
        assert_eq!(events(&all), ["profile", "overlay_requested", "game_detected", "game_closed"]);
        let text = format!("{all:?}");
        assert!(text.contains("juego.exe") && !text.contains("secreto") && !text.contains("banco"));
    }

    #[test]
    fn a_failure_between_two_looks_is_not_lost() {
        let mut o = Observer::default();
        let active = |n: u64| {
            let mut p = provider("a", ProviderState::Active, 0);
            (p.failures, p.last_failure) = (n, Some("driver ocupado".into()));
            facts(vec![p], state())
        };
        o.update(active(0));
        let e = o.update(active(1));
        assert_eq!((events(&e), e[0].data["last"].as_str()), (vec!["provider_failures"], Some("driver ocupado")));
        assert!(o.update(active(1)).is_empty());
        let n: usize = (2..=1000).map(|n| o.update(active(n)).len()).sum();
        assert_eq!(n, 9, "2, 4, 8… 512");
    }

    #[test]
    fn read_errors_say_which_and_disks_are_not_identifiable() {
        let disk = DeviceId::new("disk:3f2a-serie-unica");
        let look = |bad: &[&str]| {
            let make = |m: &str| SensorSnapshot {
                sensor: framelay_mock::sensor(m, Category::Storage, framelay_metrics::Unit::None, &disk).into(),
                provider: "a".into(),
                reading: if bad.contains(&m) { Reading::TemporaryFailure } else { Reading::number(1.0) },
                at_ms: None,
                period_ms: 1000,
            };
            let s = ["Storage.Temperature", "Storage.Queue.1", "Storage.Queue.2"].map(make);
            let d = DeviceInfo {
                id: disk.clone(),
                category: Category::Storage,
                name: "SSD".into(),
                vendor: None,
                properties: vec![],
                rank: 0,
            };
            Facts::new(vec![provider("a", ProviderState::Active, 0)], vec![d], &s, state(), Visibility::Unknown)
        };
        let mut o = Observer::default();
        let first = o.update(look(&[]));
        let find = |v: &[Entry], n: &str| v.iter().find(|e| e.event == n).unwrap().data.clone();
        assert_eq!(find(&first, "sensors")["available"], json!(["Storage.Queue.*", "Storage.Temperature"]));
        assert_eq!(find(&first, "device_added")["id"], "disk:1");
        assert!(!format!("{first:?}").contains("serie"));
        let e = o.update(look(&["Storage.Temperature"]));
        assert_eq!((events(&e), &e[0].data["metrics"]), (vec!["read_errors"], &json!(["Storage.Temperature"])));
        assert!(o.update(look(&["Storage.Temperature"])).is_empty());
        let e = o.update(look(&["Storage.Temperature", "Storage.Queue.2"]));
        assert_eq!(events(&e), ["read_errors"], "falla uno más");
        assert_eq!(events(&o.update(look(&[]))), ["read_errors_solved"]);
    }

    #[test]
    fn usage_is_periodic() {
        let mut o = Observer::default();
        let mut n = 0;
        for s in 0..3600 {
            n += o.usage(Duration::from_secs(s), Usage::default).is_some() as u32;
        }
        assert_eq!(n, 6);
    }
}
