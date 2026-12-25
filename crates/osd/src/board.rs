//! Qué va en el overlay: las filas del motor, agrupadas y en texto. Sin nada de Windows.

use framelay_metrics::{Category, Reading, Unit, Value};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Design {
    /// Cifra grande, fotogramas y una barra por componente.
    #[default]
    Panel,
    /// Una tira fina.
    Line,
    /// Solo los FPS.
    Fps,
}

impl Design {
    pub const ALL: [(Self, &'static str, &'static str); 3] =
        [(Self::Panel, "panel", "Panel"), (Self::Line, "line", "Línea"), (Self::Fps, "fps", "Solo FPS")];

    /// Un nombre desconocido no debe dejar el overlay sin dibujar.
    pub fn named(s: &str) -> Self {
        Self::ALL.iter().find(|d| d.1 == s).map_or_else(Self::default, |d| d.0)
    }
}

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

    /// Como `text`, pero para ir junto a otros valores: sin dato queda la unidad («— °C»).
    fn short(&self) -> Part {
        let unit = || self.sensor.as_ref().map_or("", |s| s.unit.symbol());
        let missing =
            !matches!(&self.sensor, Some(s) if matches!(s.reading, Reading::Valid { .. } | Reading::Stale { .. }));
        let (text, dim) = if missing { (format!("— {}", unit()), true) } else { self.text() };
        Part { text: text.trim_end().replace(" °C", "°"), dim }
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

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub text: String,
    pub dim: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub label: String,
    /// De 0 a 1, si hay un porcentaje actual que enseñar.
    pub bar: Option<f32>,
    pub parts: Vec<Part>,
}

/// Contenido completo del overlay.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    pub fps: Option<Part>,
    /// Junto a la cifra grande: «1 % low», «41».
    pub notes: Vec<(String, Part)>,
    pub lines: Vec<Line>,
    /// Duración de los últimos fotogramas, o nada si no se quiere la gráfica.
    pub frames: Option<Vec<f32>>,
    pub notice: Option<String>,
}

/// Lo que se entiende solo por su unidad y puede compartir línea con los demás del mismo componente.
const TOGETHER: [&str; 15] = [
    "GPU.Usage.Total",
    "GPU.Temperature.Core",
    "GPU.Power",
    "GPU.Clock.Core",
    "GPU.Memory.Used",
    "CPU.Usage.Total",
    "CPU.Temperature.Package",
    "CPU.Power.Package",
    "CPU.Clock.Active",
    "Memory.Usage",
    "Memory.Used",
    "Storage.Temperature",
    "Storage.Activity",
    "Network.Download",
    "Network.Upload",
];

fn tag(metric: &str) -> &'static str {
    match metric.split('.').next().unwrap_or_default() {
        "GPU" => "GPU",
        "CPU" => "CPU",
        "Memory" => "RAM",
        "Storage" => "Disco",
        _ => "Red",
    }
}

impl Board {
    pub fn new(rows: &[Row], design: Design) -> Self {
        let mut b = Self::default();
        let mut groups: Vec<(String, usize)> = vec![];
        for r in rows {
            let m = r.metric();
            if m == "Performance.FPS" {
                b.fps = Some(r.short_number());
                continue;
            }
            if design == Design::Fps {
                continue;
            }
            let note = match m {
                "Performance.FPS.Low1" => "1 % low",
                "Performance.FPS.Low01" => "0,1 % low",
                "Performance.FPS.Average" => "media",
                "Performance.Frametime" => "frametime",
                _ => "",
            };
            if !note.is_empty() {
                let p = if m == "Performance.Frametime" { r.short() } else { r.short_number() };
                b.notes.push((note.into(), p));
                continue;
            }
            if !TOGETHER.contains(&m) {
                let (text, dim) = r.text();
                b.lines.push(Line { label: r.label.clone(), bar: None, parts: vec![Part { text, dim }] });
                continue;
            }
            // Dos discos o dos gráficas son dos líneas; el motor ya añade el nombre si hace falta.
            let device = r.sensor.as_ref().map_or("", |s| &s.device);
            let key = format!("{}@{device}", tag(m));
            let i = match groups.iter().find(|g| g.0 == key) {
                Some(g) => g.1,
                None => {
                    let label = match r.label.split_once(" · ") {
                        Some((_, name)) => format!("{} {name}", tag(m)),
                        None => tag(m).into(),
                    };
                    b.lines.push(Line { label, bar: None, parts: vec![] });
                    groups.push((key, b.lines.len() - 1));
                    b.lines.len() - 1
                }
            };
            let mut p = r.short();
            match m {
                "Network.Download" => p.text.insert_str(0, "↓ "),
                "Network.Upload" => p.text.insert_str(0, "↑ "),
                _ => {}
            }
            if matches!(m, "GPU.Usage.Total" | "CPU.Usage.Total" | "Memory.Usage" | "Storage.Activity") {
                b.lines[i].bar = r.number().map(|n| (n / 100.0).clamp(0.0, 1.0) as f32);
                // Junto a la barra que lo dibuja.
                b.lines[i].parts.insert(0, p);
            } else {
                b.lines[i].parts.push(p);
            }
        }
        // Sin cifra grande, sus acompañantes son líneas normales.
        if b.fps.is_none() {
            let notes = b.notes.drain(..).map(|(label, p)| Line { label, bar: None, parts: vec![p] });
            b.lines.splice(0..0, notes);
        }
        b
    }

    pub fn is_empty(&self) -> bool {
        self.fps.is_none() && self.lines.is_empty() && self.notice.is_none()
    }

    /// Lo que decide la anchura: mientras no cambie, el panel solo puede crecer.
    pub fn shape(&self) -> Vec<String> {
        let labels = self.lines.iter().map(|l| format!("{}{}", l.label, l.parts.len()));
        let notes = self.notes.iter().map(|n| n.0.clone());
        labels.chain(notes).chain([format!("{:?}{}", self.fps.is_some(), self.frames.is_some())]).collect()
    }
}

impl Row {
    /// Sin unidad: la pone el diseño al lado.
    fn short_number(&self) -> Part {
        match self.sensor.as_ref().map(|s| (&s.reading, s.unit)) {
            Some((Reading::Valid { value }, u)) => Part { text: parts(value, u).0, dim: false },
            Some((Reading::Stale { last, .. }, u)) => Part { text: parts(last, u).0, dim: true },
            _ => Part { text: "—".into(), dim: true },
        }
    }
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
    fn rows_are_grouped_by_component() {
        let rows = [
            row("Performance.FPS", "performance", "app", "frames_per_second", json!(73.6)),
            row("Performance.FPS.Low1", "performance", "app", "frames_per_second", json!(41.2)),
            row("GPU.Usage.Total", "gpu", "pci:1", "percent", json!(21.0)),
            row("CPU.Usage.Total", "cpu", "cpu:0", "percent", json!(14.6)),
            row("GPU.Temperature.Core", "gpu", "pci:1", "celsius", json!(40.0)),
            row("CPU.Temperature.Package", "cpu", "cpu:0", "celsius", json!("not_supported")),
            row("GPU.Fan.0.Speed", "gpu", "pci:1", "rpm", json!(900.0)),
        ];
        let b = Board::new(&rows, Design::Panel);
        assert_eq!(b.fps.as_ref().unwrap().text, "74");
        assert_eq!(b.notes[0].0, "1 % low");
        let got: Vec<_> = b
            .lines
            .iter()
            .map(|l| (l.label.as_str(), l.bar, l.parts.iter().map(|p| (p.text.as_str(), p.dim)).collect::<Vec<_>>()))
            .collect();
        let want = [
            ("GPU", Some(0.21), vec![("21 %", false), ("40°", false)]),
            // Nunca un cero cuando no hay sensor.
            ("CPU", Some(0.146), vec![("15 %", false), ("—°", true)]),
            ("GPU.Fan.0.Speed", None, vec![("900 RPM", false)]),
        ];
        assert_eq!(got, want);
        let only = Board::new(&rows, Design::Fps);
        assert!(only.fps.is_some() && only.lines.is_empty() && only.notes.is_empty());
        let without = Board::new(&rows[1..], Design::Panel);
        assert_eq!((without.lines[0].label.as_str(), without.notes.len()), ("1 % low", 0));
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
        assert_eq!(Design::named("otro"), Design::Panel);
    }
}
