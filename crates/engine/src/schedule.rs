//! Planificación por grupos. Lógica pura: recibe el instante actual y no duerme.

use framelay_metrics::PollGroup;
use framelay_provider_api::GroupSpec;
use std::time::Duration;

#[derive(Debug)]
pub struct Schedule {
    entries: Vec<Entry>,
}

/// Ritmo de un grupo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub period: Duration,
    pub paused: bool,
}

#[derive(Debug)]
struct Entry {
    spec: GroupSpec,
    pace: Pace,
    next: Duration,
}

/// Periodo real: el pedido, pero nunca menor que el mínimo útil de la fuente.
pub fn effective_period(spec: &GroupSpec, requested: Option<Duration>) -> Duration {
    requested.unwrap_or(spec.default_period).max(spec.min_period).max(Duration::from_millis(1))
}

impl Schedule {
    pub fn new(groups: &[GroupSpec], now: Duration, pace: impl Fn(&GroupSpec) -> Pace) -> Self {
        let entries = groups.iter().map(|s| Entry { spec: s.clone(), pace: pace(s), next: now }).collect();
        Self { entries }
    }

    /// Aplica periodos nuevos sin retrasar lo que ya estaba previsto antes.
    pub fn reconfigure(&mut self, now: Duration, pace: impl Fn(&GroupSpec) -> Pace) {
        for e in &mut self.entries {
            let new = pace(&e.spec);
            // Al reanudar se lee ya, para no mostrar un hueco.
            e.next = if e.pace.paused && !new.paused { now } else { e.next.min(now + new.period) };
            e.pace = new;
        }
    }

    fn running(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| !e.pace.paused)
    }

    /// Todo en pausa: no hay nada que consultar hasta nueva orden.
    pub fn idle(&self) -> bool {
        self.running().next().is_none()
    }

    pub fn due(&self, now: Duration) -> Option<PollGroup> {
        self.running().filter(|e| e.next <= now).min_by_key(|e| e.next).map(|e| e.spec.group)
    }

    /// Tras una suspensión o un retraso se salta lo perdido: nunca hay ráfagas para recuperar.
    pub fn done(&mut self, group: PollGroup, now: Duration) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.spec.group == group) {
            e.next += e.pace.period;
            if e.next <= now {
                e.next = now + e.pace.period;
            }
        }
    }

    pub fn wait(&self, now: Duration) -> Duration {
        self.running().map(|e| e.next.saturating_sub(now)).min().unwrap_or(Duration::from_secs(3600))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: PollGroup = PollGroup("a");
    const B: PollGroup = PollGroup("b");
    const fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    fn normal(s: &GroupSpec) -> Pace {
        Pace { period: s.default_period, paused: false }
    }

    #[test]
    fn paused_groups_sleep_and_resume_at_once() {
        let g = [GroupSpec::new(A, 100, 1), GroupSpec::new(B, 5000, 1)];
        let mut s = Schedule::new(&g, ms(0), |g| Pace { paused: g.group == A, ..normal(g) });
        assert_eq!(s.due(ms(0)), Some(B));
        s.done(B, ms(0));
        assert_eq!((s.due(ms(4000)), s.wait(ms(4000))), (None, ms(1000)));
        s.reconfigure(ms(4000), |g| Pace { paused: g.group == B, ..normal(g) });
        assert_eq!(s.due(ms(4000)), Some(A));
        s.reconfigure(ms(4000), |g| Pace { paused: true, ..normal(g) });
        assert!(s.idle() && s.due(ms(9000)).is_none() && s.wait(ms(9000)) > ms(60_000));
    }

    #[test]
    fn groups_run_at_their_own_rate() {
        let g = [GroupSpec::new(A, 100, 1), GroupSpec::new(B, 1000, 1)];
        let mut s = Schedule::new(&g, ms(0), normal);
        let (mut a, mut b) = (0, 0);
        for t in 0..2000 {
            while let Some(g) = s.due(ms(t)) {
                if g == A {
                    a += 1
                } else {
                    b += 1
                }
                s.done(g, ms(t));
            }
        }
        assert_eq!((a, b), (20, 2));
    }

    #[test]
    fn suspend_does_not_cause_a_burst() {
        let mut s = Schedule::new(&[GroupSpec::new(A, 100, 1)], ms(0), normal);
        s.done(A, ms(0));
        let resumed = ms(8 * 3600 * 1000);
        assert_eq!(s.due(resumed), Some(A));
        s.done(A, resumed);
        assert_eq!(s.due(resumed), None);
        assert_eq!(s.wait(resumed), ms(100));
    }

    #[test]
    fn minimum_period_wins_over_request() {
        let spec = GroupSpec::new(A, 1000, 500);
        assert_eq!(effective_period(&spec, Some(ms(100))), ms(500));
        assert_eq!(effective_period(&spec, Some(ms(2000))), ms(2000));
        assert_eq!(effective_period(&spec, None), ms(1000));
    }

    #[test]
    fn faster_period_applies_without_waiting_for_the_old_one() {
        let mut s = Schedule::new(&[GroupSpec::new(A, 2000, 1)], ms(0), normal);
        s.done(A, ms(0));
        s.reconfigure(ms(10), |_| Pace { period: ms(100), paused: false });
        assert_eq!(s.wait(ms(10)), ms(100));
    }
}
