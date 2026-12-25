//! Formato interno unificado de métricas. No depende de Windows ni de ningún proveedor.

use serde::{Deserialize, Serialize};

/// Identidad del dispositivo físico (dirección PCI, número de disco...), nunca su nombre comercial.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Identidad común a todos los proveedores de GPU, para poder deduplicar.
    pub fn pci(bus: u32, device: u32, function: u32) -> Self {
        Self(format!("pci:{bus:02x}:{device:02x}.{function}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Cpu,
    Gpu,
    Memory,
    Storage,
    Board,
    Network,
    Performance,
}

impl Category {
    pub const ALL: [Self; 7] =
        [Self::Cpu, Self::Gpu, Self::Memory, Self::Storage, Self::Board, Self::Network, Self::Performance];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    None,
    Celsius,
    Percent,
    Megahertz,
    Watt,
    Volt,
    Rpm,
    Byte,
    BytePerSecond,
    Millisecond,
    FramesPerSecond,
}

impl Unit {
    pub fn symbol(self) -> &'static str {
        match self {
            Unit::None => "",
            Unit::Celsius => "°C",
            Unit::Percent => "%",
            Unit::Megahertz => "MHz",
            Unit::Watt => "W",
            Unit::Volt => "V",
            Unit::Rpm => "RPM",
            Unit::Byte => "B",
            Unit::BytePerSecond => "B/s",
            Unit::Millisecond => "ms",
            Unit::FramesPerSecond => "FPS",
        }
    }
}

/// Texto corto con su unidad. Solo formato: no decide qué se muestra ni cómo.
pub fn format_value(v: &Value, unit: Unit) -> String {
    let n = match v {
        Value::Flag(b) => return if *b { "sí" } else { "no" }.into(),
        Value::Text(t) => return t.clone(),
        Value::Number(n) => *n,
    };
    match unit {
        Unit::Byte | Unit::BytePerSecond => {
            let suffix = if unit == Unit::Byte { "" } else { "/s" };
            let (mut x, mut i) = (n, 0);
            while x >= 1024.0 && i < 4 {
                x /= 1024.0;
                i += 1;
            }
            format!("{x:.1} {}{suffix}", ["B", "KiB", "MiB", "GiB", "TiB"][i])
        }
        Unit::None => format!("{n:.0}"),
        Unit::Millisecond => format!("{n:.2} ms"),
        Unit::Volt => format!("{n:.3} V"),
        Unit::Megahertz | Unit::Rpm => format!("{n:.0} {}", unit.symbol()),
        _ => format!("{n:.1} {}", unit.symbol()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    Number,
    Text,
    Flag,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Text(String),
    Flag(bool),
}

/// Resultado de leer un sensor. Solo `Valid` y `Stale` contienen un valor,
/// así que un sensor ausente no puede acabar mostrándose como cero.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Reading {
    Valid {
        value: Value,
    },
    /// El sensor existe, pero ahora mismo no tiene nada que medir.
    SensorUnavailable,
    TemporaryFailure,
    DeviceDisconnected,
    /// El proveedor aún no ha entregado la primera lectura o está parado.
    ProviderNotStarted,
    Stale {
        last: Value,
        age_ms: u64,
    },
    NotSupported,
    /// Nadie necesita este dato ahora, así que no se consulta.
    Paused,
}

impl Reading {
    /// NaN e infinito nunca son lecturas válidas.
    pub fn number(v: f64) -> Self {
        if v.is_finite() { Reading::Valid { value: Value::Number(v) } } else { Reading::TemporaryFailure }
    }

    pub fn text(v: impl Into<String>) -> Self {
        Reading::Valid { value: Value::Text(v.into()) }
    }

    pub fn flag(v: bool) -> Self {
        Reading::Valid { value: Value::Flag(v) }
    }

    pub fn is_valid(&self) -> bool {
        matches!(self, Reading::Valid { .. })
    }

    /// Valor numérico únicamente si la lectura es válida y actual.
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Reading::Valid { value: Value::Number(v) } => Some(*v),
            _ => None,
        }
    }
}

/// Grupo de sensores que se consultan juntos y con la misma frecuencia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct PollGroup(pub &'static str);

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SensorDescriptor {
    /// Identificador estable, p. ej. `GPU.Temperature.Core`.
    pub metric: String,
    pub name: String,
    pub category: Category,
    pub unit: Unit,
    pub value_type: ValueType,
    pub device: DeviceId,
    pub group: PollGroup,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub category: Category,
    pub name: String,
    pub vendor: Option<String>,
    /// Datos fijos: núcleos, capacidad, módulos... Nunca números de serie ni MAC.
    pub properties: Vec<(String, String)>,
    /// Importancia dentro de su categoría, para elegir el dispositivo principal.
    /// GPU: bytes de VRAM. Disco: 1 si contiene Windows.
    pub rank: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_finite_numbers_are_never_valid() {
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Reading::number(v), Reading::TemporaryFailure);
        }
        assert_eq!(Reading::number(0.0).as_number(), Some(0.0));
    }

    #[test]
    fn readings_survive_a_round_trip_and_have_short_texts() {
        for r in [
            Reading::number(1.5),
            Reading::text("x"),
            Reading::flag(true),
            Reading::NotSupported,
            Reading::Stale { last: Value::Number(5.0), age_ms: 1 },
        ] {
            let j = serde_json::to_string(&r).unwrap();
            assert_eq!(serde_json::from_str::<Reading>(&j).unwrap(), r, "{j}");
        }
        for (n, u, want) in [
            (1536.0, Unit::Byte, "1.5 KiB"),
            (0.0, Unit::BytePerSecond, "0.0 B/s"),
            (0.9555, Unit::Volt, "0.956 V"),
            (61.04, Unit::Celsius, "61.0 °C"),
            (5432.6, Unit::Megahertz, "5433 MHz"),
        ] {
            assert_eq!(format_value(&Value::Number(n), u), want);
        }
    }

    #[test]
    fn missing_sensor_has_no_number() {
        for r in [
            Reading::SensorUnavailable,
            Reading::TemporaryFailure,
            Reading::DeviceDisconnected,
            Reading::ProviderNotStarted,
            Reading::NotSupported,
            Reading::Stale { last: Value::Number(5.0), age_ms: 1 },
        ] {
            assert_eq!(r.as_number(), None);
        }
    }
}
