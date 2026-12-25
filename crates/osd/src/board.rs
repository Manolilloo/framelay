//! Las filas que envía el motor, y cómo se leen de un vistazo. Sin nada de Windows.

use framelay_metrics::{Category, Reading, Unit, Value};
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Sensor {
    pub metric: String,
    pub category: Category,
    pub device: String,
    pub unit: Unit,
    #[serde(flatten)]
    pub reading: Reading,
}

/// Una fila tal como la envía el motor.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Row {
    pub label: String,
    #[serde(default)]
    pub request: String,
    /// `None`: este equipo no tiene esa métrica.
    pub sensor: Option<Sensor>,
}

impl Row {
    pub fn metric(&self) -> &str {
        self.sensor.as_ref().map_or(&self.request, |s| &s.metric)
    }

    pub fn number(&self) -> Option<f64> {
        self.sensor.as_ref()?.reading.as_number()
    }

    /// Valor en texto, y si debe verse atenuado por no ser una lectura actual.
    pub fn text(&self) -> (String, bool) {
        let join = |v: &Value, u| {
            let (n, u) = parts(v, u);
            if u.is_empty() { n } else { format!("{n} {u}") }
        };
        let Some(s) = &self.sensor else { return ("no disponible".into(), true) };
        match &s.reading {
            Reading::Valid { value } => (join(value, s.unit), false),
            Reading::Stale { last, .. } => (join(last, s.unit), true),
            Reading::NotSupported => ("no compatible".into(), true),
            Reading::ProviderNotStarted | Reading::Paused => ("…".into(), true),
            _ => ("—".into(), true),
        }
    }

    /// Número y unidad por separado. Sin dato queda la unidad: «— °C».
    pub fn shown(&self) -> Shown {
        let Some(s) = &self.sensor else { return Shown::default() };
        let (v, dim) = match &s.reading {
            Reading::Valid { value } => (value, false),
            Reading::Stale { last, .. } => (last, true),
            _ => return Shown { unit: brief(s.unit.symbol()), ..Shown::default() },
        };
        let (number, unit) = parts(v, s.unit);
        // Los FPS ya lo dicen en su nombre.
        let unit = if s.unit == Unit::FramesPerSecond { "" } else { brief(unit) };
        Shown { number, unit, dim }
    }
}

fn brief(unit: &'static str) -> &'static str {
    match unit {
        "°C" => "°",
        // Sin dato: lo que se leerá cuando lo haya.
        "B" => "GB",
        "B/s" => "MB/s",
        "FPS" => "",
        u => u,
    }
}

/// Un valor listo para dibujar.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub number: String,
    pub unit: &'static str,
    /// No es una lectura actual.
    pub dim: bool,
}

impl Default for Shown {
    fn default() -> Self {
        Self { number: "—".into(), unit: "", dim: true }
    }
}

/// Número y unidad, con coma decimal y solo los decimales que se aprovechan de un vistazo.
pub fn parts(v: &Value, unit: Unit) -> (String, &'static str) {
    let n = match v {
        Value::Flag(b) => return (if *b { "sí" } else { "no" }.into(), ""),
        Value::Text(t) => return (t.clone(), ""),
        Value::Number(n) => *n,
    };
    let (n, decimals, unit) = match unit {
        Unit::Byte | Unit::BytePerSecond => {
            let speed = unit == Unit::BytePerSecond;
            let names = if speed { ["KB/s", "MB/s", "GB/s", "TB/s"] } else { ["KB", "MB", "GB", "TB"] };
            let (mut x, mut i) = (n / 1024.0, 0);
            // La velocidad pequeña se lee mejor como «0,4 MB/s» que saltando de unidad.
            while i < 3 && (x >= 1000.0 || (speed && i == 0 && x >= 100.0)) {
                x /= 1024.0;
                i += 1;
            }
            (x, (i > 0 && x < 100.0) as usize, names[i])
        }
        Unit::Millisecond => (n, 1, "ms"),
        Unit::Volt => (n, 3, "V"),
        Unit::Megahertz if n >= 1000.0 => (n / 1000.0, 2, "GHz"),
        u => (n, 0, u.symbol()),
    };
    // «-0» no es una lectura.
    let text = format!("{:.decimals$}", if n.abs() < 0.5f64.powi(12) { 0.0 } else { n });
    (text.replace('.', ","), unit)
}

/// Mediana y límite a partir del cual un fotograma es un tirón: casi el doble de lo normal.
pub fn frames_scale(frames: &[f32]) -> Option<(f32, f32)> {
    let mut v: Vec<f32> = frames.iter().copied().filter(|f| f.is_finite() && *f > 0.0).collect();
    if v.is_empty() {
        return None;
    }
    let half = v.len() / 2;
    let m = *v.select_nth_unstable_by(half, f32::total_cmp).1;
    Some((m, m * 1.8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    fn row(metric: &str, category: &str, device: &str, unit: &str, value: Json) -> Row {
        let mut s =
            json!({ "metric": metric, "category": category, "device": device, "unit": unit, "status": "valid" });
        match value {
            Json::String(status) => s["status"] = status.into(),
            v => s["value"] = v,
        }
        Row::deserialize(json!({ "label": metric, "request": metric, "sensor": s, "futuro": 1 })).unwrap()
    }

    #[test]
    fn a_missing_reading_is_never_a_number() {
        let text = |v| row("GPU.Usage.Total", "gpu", "x", "percent", v).text();
        for (status, want) in [
            ("sensor_unavailable", "—"),
            ("not_supported", "no compatible"),
            ("paused", "…"),
            ("temporary_failure", "—"),
        ] {
            assert_eq!(text(json!(status)), (want.into(), true));
        }
        assert_eq!(Row { label: "x".into(), request: "GPU.Nada".into(), sensor: None }.text().0, "no disponible");
        assert_eq!(text(json!(0.0)), ("0 %".into(), false), "un cero de verdad sí se enseña");
        let shown = |v, unit| {
            let s = row("GPU.X", "gpu", "x", unit, v).shown();
            (s.number, s.unit, s.dim)
        };
        assert_eq!(shown(json!("not_supported"), "celsius"), ("—".into(), "°", true));
        assert_eq!(shown(json!(61.2), "celsius"), ("61".into(), "°", false));
        assert_eq!(shown(json!(73.6), "frames_per_second"), ("74".into(), "", false));
    }

    #[test]
    fn numbers_are_short_and_spanish() {
        let gib = 1024f64.powi(3);
        for (n, u, want) in [
            (13.54, Unit::Millisecond, ("13,5", "ms")),
            (18.6 * gib, Unit::Byte, ("18,6", "GB")),
            (225.4 * gib, Unit::Byte, ("225", "GB")),
            (420_000.0, Unit::BytePerSecond, ("0,4", "MB/s")),
            (2048.0, Unit::BytePerSecond, ("2", "KB/s")),
            (0.0, Unit::BytePerSecond, ("0", "KB/s")),
            (5342.0, Unit::Megahertz, ("5,34", "GHz")),
            (210.0, Unit::Megahertz, ("210", "MHz")),
            (0.955, Unit::Volt, ("0,955", "V")),
            (-0.00001, Unit::Watt, ("0", "W")),
        ] {
            let (n, u) = parts(&Value::Number(n), u);
            assert_eq!((n.as_str(), u), want);
        }
    }

    #[test]
    fn stutter_is_relative_to_the_usual_frame() {
        assert_eq!(frames_scale(&[]), None);
        let (m, limit) = frames_scale(&[10.0, 10.0, 11.0, 30.0, 9.0]).unwrap();
        assert_eq!(m, 10.0);
        assert!(limit > 11.0 && limit < 30.0);
    }
}
