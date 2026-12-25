//! Elección de fuente cuando varios proveedores ofrecen la misma métrica del mismo dispositivo.

use framelay_metrics::{DeviceId, Reading};
use std::{collections::HashMap, time::Duration};

#[derive(Clone, Debug)]
pub struct Candidate<'a> {
    pub provider: &'a str,
    pub priority: u8,
    /// Lectura con la caducidad ya aplicada.
    pub reading: &'a Reading,
    pub consecutive_failures: u32,
    pub valid_since: Option<Duration>,
}

#[derive(Clone, Copy, Debug)]
pub struct Policy {
    /// Fallos temporales seguidos que se toleran antes de cambiar de fuente.
    pub tolerated_failures: u32,
    /// Tiempo que debe llevar estable una fuente mejor para volver a ella.
    pub recovery: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self { tolerated_failures: 2, recovery: Duration::from_secs(5) }
    }
}

type Key = (DeviceId, String);

#[derive(Default, Debug)]
pub struct Selector {
    pub policy: Policy,
    current: HashMap<Key, String>,
    /// Fuente elegida por el usuario para una métrica, en cualquier dispositivo.
    preferred: HashMap<String, String>,
}

impl Selector {
    pub fn prefer(&mut self, metric: &str, provider: Option<&str>) {
        match provider {
            Some(p) => self.preferred.insert(metric.into(), p.into()),
            None => self.preferred.remove(metric),
        };
        // Una decisión explícita se aplica ya, sin periodo de estabilidad.
        self.current.retain(|(_, m), _| m != metric);
    }

    /// Devuelve el índice de la fuente elegida. Los valores nunca se mezclan ni promedian.
    pub fn choose(&mut self, device: &DeviceId, metric: &str, cands: &[Candidate<'_>], now: Duration) -> Option<usize> {
        if cands.len() == 1 {
            return Some(0);
        }
        let preferred = self.preferred.get(metric);
        let rank = |c: &Candidate<'_>| (preferred.is_some_and(|p| p == c.provider), c.priority);
        let best_valid = cands.iter().enumerate().filter(|(_, c)| c.reading.is_valid()).max_by_key(|(_, c)| rank(c));

        let key = (device.clone(), metric.to_owned());
        let current = self.current.get(&key).and_then(|p| cands.iter().position(|c| c.provider == p));

        let chosen = match (current, best_valid) {
            // Nada válido: se mantiene la fuente para informar de su estado real.
            (cur, None) => cur.or_else(|| (0..cands.len()).max_by_key(|&i| rank(&cands[i])))?,
            (None, Some((best, _))) => best,
            (Some(cur), Some((best, b))) => {
                let c = &cands[cur];
                let tolerable =
                    *c.reading == Reading::TemporaryFailure && c.consecutive_failures <= self.policy.tolerated_failures;
                if c.reading.is_valid() {
                    let stable = b.valid_since.is_some_and(|s| now.saturating_sub(s) >= self.policy.recovery);
                    if rank(b) > rank(c) && stable { best } else { cur }
                } else if tolerable {
                    cur
                } else {
                    best
                }
            }
        };
        self.current.insert(key, cands[chosen].provider.to_owned());
        Some(chosen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn s(v: u64) -> Duration {
        Duration::from_secs(v)
    }

    struct Bench {
        sel: Selector,
        dev: DeviceId,
    }

    impl Bench {
        fn new() -> Self {
            Self { sel: Selector::default(), dev: DeviceId::pci(1, 0, 0) }
        }

        /// a: prioridad 100, b: prioridad 50. (lectura, fallos, válida desde)
        fn pick(&mut self, a: (&Reading, u32, Option<u64>), b: (&Reading, u32, Option<u64>), now: u64) -> &'static str {
            let c = [
                Candidate {
                    provider: "a",
                    priority: 100,
                    reading: a.0,
                    consecutive_failures: a.1,
                    valid_since: a.2.map(s),
                },
                Candidate {
                    provider: "b",
                    priority: 50,
                    reading: b.0,
                    consecutive_failures: b.1,
                    valid_since: b.2.map(s),
                },
            ];
            ["a", "b"][self.sel.choose(&self.dev, "GPU.Temperature.Core", &c, s(now)).unwrap()]
        }
    }

    #[test]
    fn fails_over_and_returns_only_when_stable() {
        let (ok, bad) = (Reading::number(50.0), Reading::TemporaryFailure);
        let mut t = Bench::new();
        assert_eq!(t.pick((&ok, 0, Some(0)), (&ok, 0, Some(0)), 1), "a");
        assert_eq!(t.pick((&bad, 1, None), (&ok, 0, Some(0)), 2), "a", "un fallo puntual no cambia de fuente");
        assert_eq!(t.pick((&bad, 3, None), (&ok, 0, Some(0)), 3), "b");
        assert_eq!(t.pick((&ok, 0, Some(4)), (&ok, 0, Some(0)), 5), "b", "todavía no es estable");
        assert_eq!(t.pick((&ok, 0, Some(4)), (&ok, 0, Some(0)), 9), "a");
    }

    #[test]
    fn disconnect_or_stale_switches_at_once() {
        let ok = Reading::number(50.0);
        let stale = Reading::Stale { last: framelay_metrics::Value::Number(1.0), age_ms: 9000 };
        for bad in [Reading::DeviceDisconnected, stale, Reading::NotSupported] {
            let mut t = Bench::new();
            t.pick((&ok, 0, Some(0)), (&ok, 0, Some(0)), 1);
            assert_eq!(t.pick((&bad, 1, None), (&ok, 0, Some(0)), 2), "b");
        }
    }

    #[test]
    fn user_preference_beats_priority_but_still_fails_over() {
        let (ok, lost) = (Reading::number(1.0), Reading::DeviceDisconnected);
        let mut t = Bench::new();
        t.sel.prefer("GPU.Temperature.Core", Some("b"));
        assert_eq!(t.pick((&ok, 0, Some(0)), (&ok, 0, Some(0)), 1), "b");
        assert_eq!(t.pick((&ok, 0, Some(0)), (&lost, 1, None), 2), "a");
    }

    #[test]
    fn all_failed_keeps_reporting_the_same_source() {
        let (ok, bad) = (Reading::number(1.0), Reading::TemporaryFailure);
        let mut t = Bench::new();
        t.pick((&ok, 0, Some(0)), (&ok, 0, Some(0)), 1);
        assert_eq!(t.pick((&bad, 9, None), (&bad, 9, None), 2), "a");
    }
}
