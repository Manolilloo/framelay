//! Histórico acotado en memoria y estadísticas. Nunca escribe en disco.

mod frames;
pub use frames::{FrameStats, frame_stats};

/// Buffer circular de (instante en ms, valor). 8 bytes por punto.
#[derive(Clone, Debug)]
pub struct Ring {
    points: Vec<(u32, f32)>,
    head: usize,
    capacity: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Summary {
    pub count: usize,
    pub average: f64,
    pub min: f64,
    pub max: f64,
    /// Variación por segundo según regresión lineal. Requiere dos instantes distintos.
    pub trend_per_second: Option<f64>,
}

impl Ring {
    pub fn new(capacity: usize) -> Self {
        Self { points: Vec::new(), head: 0, capacity: capacity.max(1) }
    }

    pub fn push(&mut self, at_ms: u64, value: f64) {
        // u32 en ms da la vuelta a los 49 días; las restas usan aritmética modular.
        let p = (at_ms as u32, value as f32);
        if self.points.len() < self.capacity {
            self.points.push(p);
        } else {
            self.points[self.head] = p;
            self.head = (self.head + 1) % self.capacity;
        }
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Del más antiguo al más reciente.
    pub fn iter(&self) -> impl Iterator<Item = (u32, f32)> + '_ {
        let (b, a) = self.points.split_at(self.head);
        a.iter().chain(b).copied()
    }

    pub fn summary(&self, now_ms: u64, window_ms: u32) -> Option<Summary> {
        let now = now_ms as u32;
        let (mut n, mut sum, mut min, mut max) = (0usize, 0f64, f64::INFINITY, f64::NEG_INFINITY);
        let (mut st, mut stt, mut stv) = (0f64, 0f64, 0f64);
        for (t, v) in self.iter() {
            let age = now.wrapping_sub(t);
            if age > window_ms {
                continue;
            }
            let (x, v) = (-(age as f64) / 1000.0, v as f64);
            n += 1;
            sum += v;
            min = min.min(v);
            max = max.max(v);
            st += x;
            stt += x * x;
            stv += x * v;
        }
        if n == 0 {
            return None;
        }
        let den = n as f64 * stt - st * st;
        let trend = (den > 1e-9).then(|| (n as f64 * stv - st * sum) / den);
        Some(Summary { count: n, average: sum / n as f64, min, max, trend_per_second: trend })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_is_bounded_and_ordered() {
        let mut r = Ring::new(3);
        for i in 0..10u64 {
            r.push(i * 100, i as f64);
        }
        assert_eq!(r.iter().collect::<Vec<_>>(), [(700, 7.0), (800, 8.0), (900, 9.0)]);
    }

    #[test]
    fn summary_respects_window_and_trend() {
        let mut r = Ring::new(100);
        for i in 0..=10u64 {
            r.push(i * 1000, 2.0 * i as f64);
        }
        let s = r.summary(10_000, 4000).unwrap();
        assert_eq!((s.count, s.min, s.max, s.average), (5, 12.0, 20.0, 16.0));
        assert!((s.trend_per_second.unwrap() - 2.0).abs() < 1e-6);
        assert!(r.summary(60_000, 1000).is_none());
    }

    #[test]
    fn single_point_has_no_trend() {
        let mut r = Ring::new(4);
        r.push(0, 1.0);
        assert_eq!(r.summary(0, 1000).unwrap().trend_per_second, None);
    }

    #[test]
    fn survives_u32_wraparound() {
        let mut r = Ring::new(4);
        let base = u32::MAX as u64;
        r.push(base - 500, 1.0);
        r.push(base + 500, 3.0);
        let s = r.summary(base + 500, 2000).unwrap();
        assert_eq!((s.count, s.average), (2, 2.0));
    }
}
