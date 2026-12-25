//! Qué va al límite, a partir de lecturas de verdad. No adivina: sin datos, lo dice.

use crate::{Row, design::ADVICE};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Advice {
    /// No hay ningún juego que medir.
    #[default]
    Waiting,
    /// Hay un juego, pero todavía ningún fotograma suyo.
    NoFrames,
    /// Windows no deja medir fotogramas a este usuario.
    NoPermit,
    /// Ya le deja, a partir de la próxima vez que inicie sesión.
    Relogin,
    /// Faltan lecturas para decir algo.
    Unknown,
    Fine,
    Vram,
    Gpu,
    Cpu,
}

impl Advice {
    pub fn of(rows: &[Row]) -> Self {
        let [fps, gpu, cpu, used, total] =
            ADVICE.map(|m| rows.iter().find(|r| r.request == m || r.metric() == m).and_then(Row::number));
        if fps.is_none() {
            return Self::Waiting;
        }
        if let (Some(u), Some(t)) = (used, total)
            && t > 0.0
            && u / t > 0.93
        {
            return Self::Vram;
        }
        match (gpu, cpu) {
            (Some(g), _) if g > 94.0 => Self::Gpu,
            (_, Some(c)) if c > 92.0 => Self::Cpu,
            (Some(_), Some(_)) => Self::Fine,
            _ => Self::Unknown,
        }
    }

    /// Por qué no hay FPS. `permit`: lo que dice el motor en `setup.fps`; `open`: hay un juego.
    pub fn explain(self, permit: &str, open: bool) -> Self {
        match (self, permit) {
            (Self::Waiting, "missing") => Self::NoPermit,
            (Self::Waiting, "relogin") => Self::Relogin,
            (Self::Waiting, _) if open => Self::NoFrames,
            _ => self,
        }
    }

    /// No hay fotogramas de los que hablar.
    fn idle(self) -> bool {
        matches!(self, Self::Waiting | Self::NoFrames | Self::NoPermit | Self::Relogin)
    }

    /// Qué pasa y qué se puede hacer.
    pub fn text(self) -> (&'static str, &'static str) {
        match self {
            Self::Waiting => ("Esperando un juego", "Los FPS salen al abrirlo"),
            Self::NoFrames => ("Aún no llegan los FPS", "El juego está abierto"),
            Self::NoPermit => ("Falta el permiso de FPS", "Pulsa «Activar FPS» en Framelay"),
            Self::Relogin => ("Falta reiniciar la sesión", "Cierra sesión y vuelve a entrar"),
            Self::Unknown => ("Sin datos suficientes", "Faltan lecturas para aconsejar"),
            Self::Fine => ("Nada va al límite", "Ni la gráfica ni el procesador"),
            Self::Vram => ("La VRAM está casi llena", "Baja la calidad de las texturas"),
            Self::Gpu => ("La gráfica va al límite", "Baja la resolución o los efectos"),
            Self::Cpu => ("El procesador va al límite", "Baja la distancia de dibujado"),
        }
    }

    pub fn limits(self) -> bool {
        matches!(self, Self::Vram | Self::Gpu | Self::Cpu)
    }
}

/// Un pico suelto no debe cambiar el consejo: solo cambia si dura.
#[derive(Clone, Debug, Default)]
pub struct Advisor {
    pub now: Advice,
    next: Option<(Advice, Instant)>,
}

impl Advisor {
    const LASTS: Duration = Duration::from_secs(2);

    pub fn update(&mut self, new: Advice, t: Instant) {
        if new == self.now {
            self.next = None;
            return;
        }
        // Al empezar o acabar un juego no hay nada que esperar.
        let start = self.now.idle() || self.now == Advice::Unknown || new.idle();
        let since = self.next.filter(|n| n.0 == new).map_or(t, |n| n.1);
        if start || t.duration_since(since) >= Self::LASTS {
            (self.now, self.next) = (new, None);
        } else {
            self.next = Some((new, since));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    fn rows(values: [Option<f64>; 5]) -> Vec<Row> {
        let one = |(m, v): (&str, Option<f64>)| {
            let status = if v.is_some() { "valid" } else { "sensor_unavailable" };
            let s = json!({ "metric": m, "category": "gpu", "device": "x", "unit": "percent", "status": status, "value": v });
            Row::deserialize(json!({ "label": m, "request": m, "sensor": s })).unwrap()
        };
        ADVICE.into_iter().zip(values).map(one).collect()
    }

    #[test]
    fn it_only_speaks_from_real_readings() {
        let of = |fps, gpu, cpu, used| Advice::of(&rows([fps, gpu, cpu, used, Some(16.0)]));
        let (yes, no) = (Some(60.0), None);
        assert_eq!(of(no, Some(99.0), Some(99.0), Some(15.9)), Advice::Waiting);
        assert_eq!(of(yes, no, Some(40.0), no), Advice::Unknown);
        assert_eq!(of(yes, Some(50.0), Some(40.0), no), Advice::Fine);
        assert_eq!(of(yes, Some(97.0), Some(99.0), Some(8.0)), Advice::Gpu);
        assert_eq!(of(yes, Some(60.0), Some(99.0), Some(8.0)), Advice::Cpu);
        assert_eq!(of(yes, Some(97.0), Some(40.0), Some(15.5)), Advice::Vram);
        assert_eq!(Advice::of(&[]), Advice::Waiting);
        let why = |a: Advice, p, open| a.explain(p, open);
        assert_eq!(why(Advice::Waiting, "missing", true), Advice::NoPermit);
        assert_eq!(why(Advice::Waiting, "relogin", false), Advice::Relogin);
        assert_eq!(
            (why(Advice::Waiting, "ok", true), why(Advice::Waiting, "ok", false)),
            (Advice::NoFrames, Advice::Waiting)
        );
        assert_eq!(why(Advice::Gpu, "missing", true), Advice::Gpu, "si hay FPS, no falta nada");
    }

    #[test]
    fn a_spike_does_not_change_it() {
        let (mut a, t) = (Advisor::default(), Instant::now());
        let s = |n| t + Duration::from_secs(n);
        a.update(Advice::Fine, t);
        assert_eq!(a.now, Advice::Fine);
        a.update(Advice::Gpu, s(1));
        a.update(Advice::Fine, s(2));
        a.update(Advice::Gpu, s(3));
        a.update(Advice::Gpu, s(4));
        assert_eq!(a.now, Advice::Fine);
        a.update(Advice::Gpu, s(5));
        assert_eq!(a.now, Advice::Gpu);
        a.update(Advice::Waiting, s(5));
        assert_eq!(a.now, Advice::Waiting);
    }
}
