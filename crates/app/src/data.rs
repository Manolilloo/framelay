//! Lo que la ventana recuerda del último minuto. Sin nada de Windows.

use framelay_osd::{Row, frames_scale};
use serde_json::Value;
use std::collections::VecDeque;

/// Segundos que se ven en las gráficas.
pub const SPAN: f64 = 60.0;
const KEEP: f64 = SPAN + 6.0;
/// Una lectura deja de valer pasados estos segundos.
const VALID: f64 = 3.0;

/// Parte de la altura que ocupa un valor. Un hueco sigue siéndolo: `NaN.min(1.0)` daría 1.
pub fn share(v: f32, top: f32) -> f32 {
    if v.is_nan() { v } else { (v / top).min(1.0) }
}

/// Métricas de la pantalla de inicio. La posición es su número de serie.
pub const HOME: [&str; 18] = [
    "Performance.FPS",
    "Performance.FPS.Low1",
    "Performance.FPS.Low01",
    "Performance.Frametime",
    "GPU.Usage.Total",
    "GPU.Temperature.Core",
    "GPU.Power",
    "GPU.Memory.Used",
    "GPU.Clock.Core",
    "CPU.Usage.Total",
    "CPU.Temperature.Package",
    "CPU.Power.Package",
    "CPU.Clock.Active",
    "Memory.Usage",
    "Memory.Used",
    "Memory.Available",
    "Network.Download",
    "Network.Upload",
];
pub const FPS: usize = 0;
pub const LOW1: usize = 1;
pub const LOW01: usize = 2;
pub const MS: usize = 3;
pub const GPU: usize = 4;
pub const GPU_T: usize = 5;
pub const GPU_W: usize = 6;
pub const VRAM: usize = 7;
pub const GPU_F: usize = 8;
pub const CPU: usize = 9;
pub const CPU_T: usize = 10;
pub const CPU_W: usize = 11;
pub const CPU_F: usize = 12;
pub const RAM: usize = 13;
pub const RAM_U: usize = 14;
pub const RAM_L: usize = 15;
pub const NET: usize = 16;
pub const NET_S: usize = 17;
/// De todos los discos, para la columna de almacenamiento.
pub const DISKS: [&str; 2] = ["Storage.Space.Free@*", "Storage.Temperature@*"];

#[derive(Default)]
pub struct Series(VecDeque<(f64, f32)>);

impl Series {
    /// `NaN` deja un hueco: no había dato en ese momento.
    pub fn push(&mut self, t: f64, v: f32) {
        self.0.push_back((t, v));
        while self.0.front().is_some_and(|p| p.0 < t - KEEP) {
            self.0.pop_front();
        }
    }

    /// Lo que el motor ya sabía antes de abrir la ventana.
    pub fn seed(&mut self, now: f64, history: &Value) {
        let points = history["points"].as_array().map_or(&[][..], Vec::as_slice);
        let first = self.0.front().map_or(f64::INFINITY, |p| p.0);
        let old = points.iter().filter_map(|p| Some((now - p[0].as_f64()? / 1000.0, p[1].as_f64()? as f32)));
        let mut all = VecDeque::<(f64, f32)>::new();
        for p in old.filter(|p| p.0 < first) {
            // El motor no guarda los ratos sin dato: aquí se marcan para no unirlos con una recta.
            if let Some(b) = all.back().filter(|b| p.0 - b.0 > VALID) {
                all.push_back((b.0 + VALID, f32::NAN));
            }
            all.push_back(p);
        }
        all.append(&mut self.0);
        self.0 = all;
    }

    /// Valor vigente en `t`. Una lectura vieja no vale para un instante posterior.
    pub fn at(&self, t: f64) -> Option<f32> {
        let i = self.0.partition_point(|p| p.0 <= t);
        let p = self.0.get(i.checked_sub(1)?)?;
        (t - p.0 < VALID && !p.1.is_nan()).then_some(p.1)
    }

    /// Puntos entre `from` y `to`, con uno de más a cada lado para que la curva llegue a los bordes.
    pub fn between(&self, from: f64, to: f64) -> impl Iterator<Item = (f64, f32)> + '_ {
        let a = self.0.partition_point(|p| p.0 < from).saturating_sub(1);
        let b = (self.0.partition_point(|p| p.0 <= to) + 1).min(self.0.len());
        self.0.range(a..b).copied()
    }

    /// Instante del primer dato que se conserva.
    pub fn start(&self) -> Option<f64> {
        self.0.iter().find(|p| !p.1.is_nan()).map(|p| p.0)
    }

    pub fn max(&self) -> f32 {
        self.0.iter().map(|p| p.1).filter(|v| !v.is_nan()).fold(0.0, f32::max)
    }
}

/// Todos los fotogramas del último minuto.
#[derive(Default)]
pub struct Frames {
    all: VecDeque<(f64, f32)>,
    /// Instante del último recibido, según el motor.
    last: u64,
    pub limit: f32,
    pub usual: f32,
    /// Cuándo hubo un tirón: el primero de cada grupo de fotogramas lentos.
    pub stutters: Vec<f64>,
}

impl Frames {
    /// Añade los que falten de una respuesta de `history`. `now`: hora de la ventana.
    pub fn add(&mut self, now: f64, history: &Value) {
        let Some(engine) = history["now_ms"].as_u64() else { return };
        // El motor ha vuelto a empezar.
        if engine < self.last {
            *self = Self::default();
        }
        let points = history["points"].as_array().map_or(&[][..], Vec::as_slice);
        let mut newest = self.last;
        for p in points {
            let (Some(age), Some(v)) = (p[0].as_u64(), p[1].as_f64()) else { continue };
            let at = engine.saturating_sub(age);
            // Varios fotogramas pueden acabar en el mismo milisegundo, pero llegan en el mismo bloque.
            if at > self.last || self.last == 0 {
                self.all.push_back((now - age as f64 / 1000.0, v as f32));
                newest = newest.max(at);
            }
        }
        let changed = newest != self.last;
        self.last = newest;
        while self.all.front().is_some_and(|p| p.0 < now - KEEP) {
            self.all.pop_front();
        }
        if changed {
            self.review();
        }
    }

    fn review(&mut self) {
        let v: Vec<f32> = self.all.iter().map(|f| f.1).collect();
        (self.usual, self.limit) = frames_scale(&v).unwrap_or_default();
        self.stutters.clear();
        let mut slow = false;
        for (t, v) in &self.all {
            let now = *v > self.limit;
            if now && !slow {
                self.stutters.push(*t);
            }
            slow = now;
        }
    }

    pub fn stutters_since(&self, t: f64) -> usize {
        self.stutters.iter().filter(|s| **s >= t).count()
    }

    /// Los `n` anteriores a `t`, del más reciente al más antiguo.
    pub fn before(&self, t: f64, n: usize) -> impl Iterator<Item = f32> + '_ {
        let end = self.all.partition_point(|p| p.0 <= t);
        self.all.range(..end).rev().take(n).map(|p| p.1)
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

/// La fila de una métrica entre las que ha devuelto `watch`.
pub fn row<'a>(rows: &'a [Row], request: &str) -> Option<&'a Row> {
    rows.iter().find(|r| r.request == request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_gap_is_never_drawn_as_a_value() {
        assert!(share(f32::NAN, 100.0).is_nan());
        assert_eq!((share(50.0, 100.0), share(300.0, 100.0)), (0.5, 1.0));
        let mut s = Series::default();
        s.seed(100.0, &json!({ "points": [[20_000, 60.0], [19_500, 61.0], [2_000, 70.0], [1_500, 71.0]] }));
        let v: Vec<_> = s.between(0.0, 100.0).map(|p| p.1).collect();
        assert!(v.len() == 5 && v[2].is_nan(), "{v:?}");
        assert_eq!((s.at(81.0), s.at(90.0), s.at(98.2)), (Some(61.0), None, Some(70.0)));
    }

    #[test]
    fn series_remember_a_minute_and_admit_gaps() {
        let mut s = Series::default();
        for i in 0..200 {
            s.push(i as f64, if i == 190 { f32::NAN } else { i as f32 });
        }
        assert_eq!((s.at(150.4), s.at(190.5), s.at(100.0), s.at(300.0)), (Some(150.0), None, None, None));
        assert!(s.0.len() < 70 && s.max() == 199.0);
        let v: Vec<_> = s.between(195.5, 197.5).map(|p| p.0).collect();
        assert_eq!(v, [195.0, 196.0, 197.0, 198.0]);
    }

    #[test]
    fn old_points_go_before_the_new_ones() {
        let mut s = Series::default();
        s.push(100.0, 5.0);
        s.seed(100.5, &json!({ "points": [[3500, 1.0], [2500, 2.0], [100, 9.0]] }));
        assert_eq!(s.0, [(97.0, 1.0), (98.0, 2.0), (100.0, 5.0)]);
    }

    #[test]
    fn frames_are_joined_without_repeating_any() {
        let mut f = Frames::default();
        f.add(10.0, &json!({ "now_ms": 5000, "points": [[30, 10.0], [20, 10.0], [10, 10.0]] }));
        f.add(
            10.1,
            &json!({ "now_ms": 5100, "points": [[120, 10.0], [110, 10.0], [90, 40.0], [50, 41.0], [40, 10.0]] }),
        );
        assert_eq!(f.all.len(), 6);
        assert_eq!((f.stutters.len(), f.usual), (1, 10.0), "dos lentos seguidos son un tirón");
        assert_eq!(f.before(11.0, 2).collect::<Vec<_>>(), [10.0, 41.0]);
        f.add(10.2, &json!({ "now_ms": 80, "points": [[5, 8.0]] }));
        assert_eq!(f.all.len(), 1, "motor reiniciado");
        assert_eq!((f.stutters_since(0.0), f.is_empty()), (0, false));
    }
}
