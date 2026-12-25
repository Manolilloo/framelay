//! Contrato que cumple toda fuente de telemetría.

use framelay_metrics::{DeviceInfo, PollGroup, Reading, SensorDescriptor};
use std::{fmt, time::Duration};

#[derive(Clone, Debug)]
pub struct GroupSpec {
    pub group: PollGroup,
    pub default_period: Duration,
    /// Por debajo de este periodo la fuente no ofrece datos nuevos o resulta cara.
    pub min_period: Duration,
}

impl GroupSpec {
    pub const fn new(group: PollGroup, default_ms: u64, min_ms: u64) -> Self {
        Self { group, default_period: Duration::from_millis(default_ms), min_period: Duration::from_millis(min_ms) }
    }
}

#[derive(Clone, Debug)]
pub struct ProviderInfo {
    pub id: String,
    /// Mayor número = fuente preferida cuando varias ofrecen la misma métrica.
    pub priority: u8,
    pub needs_admin: bool,
    /// Si se puede prescindir de ella: qué aporta. Que falte no se presenta como un problema.
    pub optional: Option<&'static str>,
    pub groups: Vec<GroupSpec>,
    /// Tiempo máximo de una llamada antes de considerar bloqueado al proveedor.
    pub call_timeout: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Compatibility {
    Compatible,
    NotCompatible(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProviderError {
    /// Fallo puntual: se conserva el proveedor y se reintenta.
    Transient(String),
    /// El dispositivo ha desaparecido o el driver se ha reiniciado.
    DeviceLost(String),
    /// Ha cambiado el inventario. Se vuelve a detectar sin contarlo como fallo.
    TopologyChanged,
    /// El proveedor no puede seguir sin reiniciarse.
    Fatal(String),
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transient(m) => write!(f, "fallo temporal: {m}"),
            Self::DeviceLost(m) => write!(f, "dispositivo perdido: {m}"),
            Self::TopologyChanged => write!(f, "el hardware ha cambiado"),
            Self::Fatal(m) => write!(f, "fallo: {m}"),
        }
    }
}

impl std::error::Error for ProviderError {}

/// Posición del sensor dentro de su `Discovery`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SensorIdx(pub u32);

#[derive(Default, Debug)]
pub struct Discovery {
    pub devices: Vec<DeviceInfo>,
    pub sensors: Vec<(SensorDescriptor, Reading)>,
    /// Sensores que necesitan un histórico más largo de lo normal, en puntos.
    pub long: Vec<(SensorIdx, usize)>,
}

impl Discovery {
    pub fn sensor(&mut self, d: SensorDescriptor) -> SensorIdx {
        self.push(d, Reading::ProviderNotStarted)
    }

    /// Declara una métrica que esta fuente conoce pero el dispositivo no ofrece.
    pub fn unsupported(&mut self, d: SensorDescriptor) {
        self.push(d, Reading::NotSupported);
    }

    fn push(&mut self, d: SensorDescriptor, r: Reading) -> SensorIdx {
        self.sensors.push((d, r));
        SensorIdx((self.sensors.len() - 1) as u32)
    }
}

/// Destino de una ronda de lecturas. Se reutiliza para no reservar memoria en cada ronda.
#[derive(Default, Debug)]
pub struct SampleSink {
    samples: Vec<(SensorIdx, Reading)>,
    past: Vec<(SensorIdx, Duration, f64)>,
}

impl SampleSink {
    pub fn push(&mut self, sensor: SensorIdx, reading: Reading) {
        self.samples.push((sensor, reading));
    }

    pub fn number(&mut self, sensor: SensorIdx, v: f64) {
        self.push(sensor, Reading::number(v));
    }

    /// Un punto del histórico con su antigüedad, para lo que ocurre muchas veces entre dos consultas,
    /// como los fotogramas. Del más antiguo al más reciente. Si se usa, deben pasar todos por aquí:
    /// la lectura actual ya no se añade sola.
    pub fn past(&mut self, sensor: SensorIdx, age: Duration, v: f64) {
        self.past.push((sensor, age, v));
    }

    pub fn drain_past(&mut self) -> std::vec::Drain<'_, (SensorIdx, Duration, f64)> {
        self.past.drain(..)
    }

    pub fn drain(&mut self) -> std::vec::Drain<'_, (SensorIdx, Reading)> {
        self.samples.drain(..)
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.past.clear();
    }
}

/// Todas las llamadas llegan desde un único hilo, propio del proveedor.
/// La instancia se crea en ese mismo hilo, por lo que no necesita ser `Send`.
pub trait Provider {
    fn info(&self) -> ProviderInfo;
    fn probe(&mut self) -> Compatibility;
    fn start(&mut self) -> Result<Discovery, ProviderError>;
    fn poll(&mut self, group: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError>;
    /// Libera recursos. Puede llamarse sin haber arrancado y más de una vez.
    fn stop(&mut self);
}

/// Crea instancias nuevas. Es necesaria para sustituir a un proveedor bloqueado.
pub type ProviderFactory = Box<dyn Fn() -> Box<dyn Provider> + Send + Sync>;
