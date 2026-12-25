//! ¿Podrá verse una ventana normal por encima del juego? Depende de cómo presenta el juego sus
//! fotogramas, no de si usa DirectX, Vulkan u OpenGL.

use framelay_engine::SensorSnapshot;
use framelay_metrics::{Reading, Value};
use serde::Serialize;

pub const PRESENT_MODE: &str = "Performance.PresentMode";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Visibility {
    /// Todavía no hay fotogramas o no se están midiendo.
    Unknown,
    /// Windows compone la imagen o puede volver a hacerlo.
    Expected { mode: String },
    /// El juego es dueño de la pantalla.
    Blocked { mode: String, advice: &'static str },
}

const ADVICE: &str = "el juego usa pantalla completa exclusiva: elige «ventana sin bordes» en sus opciones de vídeo";

impl Visibility {
    /// `mode`: texto de `Performance.PresentMode`, tal como lo da PresentMon.
    pub fn from_present_mode(mode: Option<&str>) -> Self {
        match mode {
            None | Some("") => Self::Unknown,
            // Las dos rutas antiguas que escriben directamente en la pantalla.
            Some(m) if m.starts_with("Hardware: Legacy") => Self::Blocked { mode: m.into(), advice: ADVICE },
            Some(m) if m.starts_with("Hardware") || m.starts_with("Composed") => Self::Expected { mode: m.into() },
            Some(_) => Self::Unknown,
        }
    }
}

/// Si el overlay podrá verse sobre la aplicación medida.
pub fn visibility(sensors: &[SensorSnapshot]) -> Visibility {
    let mode = sensors.iter().find(|s| s.sensor.metric == PRESENT_MODE).and_then(|s| match &s.reading {
        Reading::Valid { value: Value::Text(t) } => Some(t.as_str()),
        _ => None,
    });
    Visibility::from_present_mode(mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use framelay_metrics::{Category, DeviceId, Unit};
    use std::sync::Arc;

    /// Los ocho textos que puede escribir PresentMon 2.6.1.
    #[test]
    fn every_presentmon_mode() {
        for (mode, want) in [
            ("Hardware: Legacy Flip", "blocked"),
            ("Hardware: Legacy Copy to front buffer", "blocked"),
            ("Hardware: Independent Flip", "expected"),
            ("Hardware Composed: Independent Flip", "expected"),
            ("Composed: Flip", "expected"),
            ("Composed: Copy with GPU GDI", "expected"),
            ("Composed: Copy with CPU GDI", "expected"),
            ("Other", "unknown"),
            ("", "unknown"),
        ] {
            let v = serde_json::to_value(Visibility::from_present_mode(Some(mode))).unwrap();
            assert_eq!(v["status"], want, "{mode}");
        }
        assert_eq!(Visibility::from_present_mode(None), Visibility::Unknown);
    }

    #[test]
    fn present_mode_reaches_the_diagnosis() {
        let id = DeviceId::new("app:target");
        let sensor = Arc::new(framelay_mock::sensor(PRESENT_MODE, Category::Performance, Unit::None, &id));
        let s = |r| {
            [SensorSnapshot { sensor: sensor.clone(), provider: "p".into(), reading: r, at_ms: None, period_ms: 1 }]
        };
        assert!(matches!(visibility(&s(Reading::text("Hardware: Legacy Flip"))), Visibility::Blocked { .. }));
        assert_eq!(visibility(&s(Reading::SensorUnavailable)), Visibility::Unknown);
        assert_eq!(visibility(&[]), Visibility::Unknown);
    }
}
