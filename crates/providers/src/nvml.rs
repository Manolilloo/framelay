//! NVIDIA NVML, cargada desde el driver instalado. Solo usa funciones de consulta.

use crate::util::{Describe, Library};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{
    ffi::{CStr, c_char, c_void},
    time::Duration,
};

pub const ID: &str = "nvidia-nvml";
const FAST: PollGroup = PollGroup("gpu-nvml");

type Dev = *mut c_void;
type F0 = unsafe extern "C" fn() -> i32;
type F1<A> = unsafe extern "C" fn(A) -> i32;
type F2<A, B> = unsafe extern "C" fn(A, B) -> i32;
type F3<A, B, C> = unsafe extern "C" fn(A, B, C) -> i32;

#[repr(C)]
struct Pci {
    legacy: [c_char; 16],
    domain: u32,
    bus: u32,
    device: u32,
    ids: [u32; 2],
    bus_id: [c_char; 32],
}

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Default)]
struct MemoryV2 {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
struct FanRpm {
    version: u32,
    fan: u32,
    speed: u32,
}

#[repr(C)]
struct TemperatureV1 {
    version: u32,
    sensor: u32,
    celsius: i32,
}

#[repr(C)]
struct FieldValue {
    field: u32,
    scope: u32,
    timestamp: i64,
    latency: i64,
    value_type: u32,
    result: i32,
    value: [u8; 8],
}

const fn version<T>(v: u32) -> u32 {
    size_of::<T>() as u32 | v << 24
}

/// Motivos de `nvmlClocksEventReason*` que indican una limitación.
const POWER_LIMIT: u64 = 0x04 | 0x80;
const THERMAL_LIMIT: u64 = 0x20 | 0x40;

struct Api {
    init: F0,
    shutdown: F0,
    error: unsafe extern "C" fn(i32) -> *const c_char,
    count: F1<*mut u32>,
    handle: F2<u32, *mut Dev>,
    name: F3<Dev, *mut c_char, u32>,
    pci: F2<Dev, *mut Pci>,
    temperature_v: Option<F2<Dev, *mut TemperatureV1>>,
    temperature: Option<F3<Dev, u32, *mut u32>>,
    power: Option<F2<Dev, *mut u32>>,
    limit: Option<F2<Dev, *mut u32>>,
    clock: Option<F3<Dev, u32, *mut u32>>,
    fans: Option<F2<Dev, *mut u32>>,
    fan_percent: Option<F3<Dev, u32, *mut u32>>,
    fan_rpm: Option<F2<Dev, *mut FanRpm>>,
    utilization: Option<F2<Dev, *mut Utilization>>,
    memory: Option<F2<Dev, *mut MemoryV2>>,
    encoder: Option<F3<Dev, *mut u32, *mut u32>>,
    decoder: Option<F3<Dev, *mut u32, *mut u32>>,
    reasons: Option<F2<Dev, *mut u64>>,
    fields: Option<F3<Dev, i32, *mut FieldValue>>,
    _lib: Library,
}

/// Código de error de NVML.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Code(i32);
const NOT_SUPPORTED: Code = Code(3);
const GPU_LOST: [i32; 3] = [9, 15, 16]; // driver descargado, GPU perdida, reinicio necesario

type Res<T> = Result<T, Code>;

fn check(r: i32) -> Res<()> {
    if r == 0 { Ok(()) } else { Err(Code(r)) }
}

/// Llama a una función opcional que escribe un entero.
macro_rules! read_u32 {
    ($f:expr, $($a:expr),*) => {{
        let f = $f.ok_or(NOT_SUPPORTED)?;
        let mut v = 0u32;
        // SAFETY: firma de nvml.h y destino válido.
        check(unsafe { f($($a),*, &mut v) }).map(|_| v as f64)
    }};
}

impl Api {
    fn load() -> Option<Self> {
        let l = Library::system("nvml.dll")?;
        // SAFETY: las firmas corresponden a nvml.h; las opcionales pueden faltar según el driver.
        unsafe {
            Some(Self {
                init: l.get(c"nvmlInit_v2")?,
                shutdown: l.get(c"nvmlShutdown")?,
                error: l.get(c"nvmlErrorString")?,
                count: l.get(c"nvmlDeviceGetCount_v2")?,
                handle: l.get(c"nvmlDeviceGetHandleByIndex_v2")?,
                name: l.get(c"nvmlDeviceGetName")?,
                pci: l.get(c"nvmlDeviceGetPciInfo_v3")?,
                temperature_v: l.get(c"nvmlDeviceGetTemperatureV"),
                temperature: l.get(c"nvmlDeviceGetTemperature"),
                power: l.get(c"nvmlDeviceGetPowerUsage"),
                limit: l.get(c"nvmlDeviceGetEnforcedPowerLimit"),
                clock: l.get(c"nvmlDeviceGetClockInfo"),
                fans: l.get(c"nvmlDeviceGetNumFans"),
                fan_percent: l.get(c"nvmlDeviceGetFanSpeed_v2"),
                fan_rpm: l.get(c"nvmlDeviceGetFanSpeedRPM"),
                utilization: l.get(c"nvmlDeviceGetUtilizationRates"),
                memory: l.get(c"nvmlDeviceGetMemoryInfo_v2"),
                encoder: l.get(c"nvmlDeviceGetEncoderUtilization"),
                decoder: l.get(c"nvmlDeviceGetDecoderUtilization"),
                reasons: l
                    .get(c"nvmlDeviceGetCurrentClocksEventReasons")
                    .or_else(|| l.get(c"nvmlDeviceGetCurrentClocksThrottleReasons")),
                fields: l.get(c"nvmlDeviceGetFieldValues"),
                _lib: l,
            })
        }
    }

    fn message(&self, c: Code) -> String {
        // SAFETY: NVML devuelve una cadena estática.
        unsafe { CStr::from_ptr((self.error)(c.0)) }.to_string_lossy().into_owned()
    }

    fn core_temperature(&self, d: Dev) -> Res<f64> {
        if let Some(f) = self.temperature_v {
            let mut t = TemperatureV1 { version: version::<TemperatureV1>(1), sensor: 0, celsius: 0 };
            // SAFETY: estructura versionada con su tamaño.
            if check(unsafe { f(d, &mut t) }).is_ok() {
                return Ok(t.celsius as f64);
            }
        }
        read_u32!(self.temperature, d, 0)
    }

    fn memory_temperature(&self, d: Dev) -> Res<f64> {
        let f = self.fields.ok_or(NOT_SUPPORTED)?;
        let mut v =
            FieldValue { field: 82, scope: 0, timestamp: 0, latency: 0, value_type: 0, result: 0, value: [0; 8] };
        // SAFETY: un único elemento.
        check(unsafe { f(d, 1, &mut v) })?;
        check(v.result)?;
        Ok(u32::from_le_bytes([v.value[0], v.value[1], v.value[2], v.value[3]]) as f64)
    }

    fn rpm(&self, d: Dev, fan: u32) -> Res<f64> {
        let f = self.fan_rpm.ok_or(NOT_SUPPORTED)?;
        let mut v = FanRpm { version: version::<FanRpm>(1), fan, speed: 0 };
        // SAFETY: estructura versionada con su tamaño.
        check(unsafe { f(d, &mut v) }).map(|_| v.speed as f64)
    }

    fn mem(&self, d: Dev) -> Res<MemoryV2> {
        let f = self.memory.ok_or(NOT_SUPPORTED)?;
        let mut v = MemoryV2 { version: version::<MemoryV2>(2), ..Default::default() };
        // SAFETY: estructura versionada con su tamaño.
        check(unsafe { f(d, &mut v) }).map(|_| v)
    }

    fn util(&self, d: Dev) -> Res<Utilization> {
        let f = self.utilization.ok_or(NOT_SUPPORTED)?;
        let mut v = Utilization::default();
        // SAFETY: destino válido.
        check(unsafe { f(d, &mut v) }).map(|_| v)
    }

    fn codec(&self, f: Option<F3<Dev, *mut u32, *mut u32>>, d: Dev) -> Res<f64> {
        let f = f.ok_or(NOT_SUPPORTED)?;
        let (mut v, mut period) = (0, 0);
        // SAFETY: destinos válidos.
        check(unsafe { f(d, &mut v, &mut period) }).map(|_| v as f64)
    }

    fn event_reasons(&self, d: Dev) -> Res<u64> {
        let f = self.reasons.ok_or(NOT_SUPPORTED)?;
        let mut v = 0;
        // SAFETY: destino válido.
        check(unsafe { f(d, &mut v) }).map(|_| v)
    }

    fn read(&self, d: Dev, m: Metric) -> Res<Reading> {
        let n = Reading::number;
        Ok(match m {
            Metric::Temperature => n(self.core_temperature(d)?),
            Metric::MemoryTemperature => n(self.memory_temperature(d)?),
            Metric::Power => n(read_u32!(self.power, d)? / 1000.0),
            Metric::PowerLimit => n(read_u32!(self.limit, d)? / 1000.0),
            Metric::PowerPercent => n(100.0 * read_u32!(self.power, d)? / read_u32!(self.limit, d)?),
            Metric::Clock(k) => n(read_u32!(self.clock, d, k)?),
            Metric::FanPercent(i) => n(read_u32!(self.fan_percent, d, i)?),
            Metric::FanRpm(i) => n(self.rpm(d, i)?),
            Metric::Usage => n(self.util(d)?.gpu as f64),
            Metric::MemoryController => n(self.util(d)?.memory as f64),
            Metric::MemoryUsed => n(self.mem(d)?.used as f64),
            Metric::MemoryFree => n(self.mem(d)?.free as f64),
            Metric::MemoryTotal => n(self.mem(d)?.total as f64),
            Metric::Encoder => n(self.codec(self.encoder, d)?),
            Metric::Decoder => n(self.codec(self.decoder, d)?),
            Metric::PowerLimited => Reading::flag(self.event_reasons(d)? & POWER_LIMIT != 0),
            Metric::ThermalLimited => Reading::flag(self.event_reasons(d)? & THERMAL_LIMIT != 0),
        })
    }
}

#[derive(Clone, Copy, Debug)]
enum Metric {
    Temperature,
    MemoryTemperature,
    Power,
    PowerLimit,
    PowerPercent,
    Clock(u32),
    FanPercent(u32),
    FanRpm(u32),
    Usage,
    MemoryController,
    MemoryUsed,
    MemoryFree,
    MemoryTotal,
    Encoder,
    Decoder,
    PowerLimited,
    ThermalLimited,
}

#[derive(Default)]
pub struct Nvml {
    api: Option<Api>,
    initialised: bool,
    sensors: Vec<(Dev, Metric, SensorIdx)>,
}

impl Provider for Nvml {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 100,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(FAST, 500, 100)],
            call_timeout: Duration::from_secs(10),
        }
    }

    fn probe(&mut self) -> Compatibility {
        self.api = Api::load();
        if self.api.is_some() {
            Compatibility::Compatible
        } else {
            Compatibility::NotCompatible("no hay driver de NVIDIA con NVML".into())
        }
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let api = self.api.as_ref().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        let fail = |w: &str, c: Code| ProviderError::Fatal(format!("{w}: {}", api.message(c)));
        // SAFETY: inicialización emparejada con `stop`.
        check(unsafe { (api.init)() }).map_err(|c| fail("nvmlInit", c))?;
        self.initialised = true;
        let mut count = 0;
        // SAFETY: destino válido.
        check(unsafe { (api.count)(&mut count) }).map_err(|c| fail("nvmlDeviceGetCount", c))?;
        let mut out = Discovery::default();
        for i in 0..count {
            let mut dev: Dev = std::ptr::null_mut();
            // SAFETY: Pci solo contiene enteros.
            let mut pci: Pci = unsafe { std::mem::zeroed() };
            let mut name = [0 as c_char; 96];
            // SAFETY: destinos válidos y tamaño real de `name`.
            let r = unsafe {
                check((api.handle)(i, &mut dev))
                    .and_then(|_| check((api.pci)(dev, &mut pci)))
                    .and_then(|_| check((api.name)(dev, name.as_mut_ptr(), name.len() as u32)))
            };
            r.map_err(|c| fail("lectura de la GPU", c))?;
            // SAFETY: NVML termina el nombre en nulo; el último byte sigue a cero en todo caso.
            let name = unsafe { CStr::from_ptr(name.as_ptr()) }.to_string_lossy().into_owned();
            let id = DeviceId::pci(pci.bus, pci.device, 0);
            let d = Describe { device: &id, category: Category::Gpu, group: FAST };
            let fans = (|| read_u32!(api.fans, dev))().unwrap_or(0.0) as u32;
            use Metric::*;
            let mut list = vec![
                (Temperature, d.number("GPU.Temperature.Core", "Temperatura", Unit::Celsius)),
                (MemoryTemperature, d.number("GPU.Temperature.Memory", "Temperatura de memoria", Unit::Celsius)),
                (Power, d.number("GPU.Power", "Consumo", Unit::Watt)),
                (PowerLimit, d.number("GPU.Power.Limit", "Límite de potencia", Unit::Watt)),
                (PowerPercent, d.number("GPU.Power.LimitPercent", "Porcentaje del límite", Unit::Percent)),
                (Clock(0), d.number("GPU.Clock.Core", "Frecuencia del núcleo", Unit::Megahertz)),
                (Clock(2), d.number("GPU.Clock.Memory", "Frecuencia de memoria", Unit::Megahertz)),
                (Clock(3), d.number("GPU.Clock.Video", "Frecuencia de vídeo", Unit::Megahertz)),
                (Usage, d.number("GPU.Usage.Total", "Uso", Unit::Percent)),
                (MemoryController, d.number("GPU.Usage.MemoryController", "Controlador de memoria", Unit::Percent)),
                (Encoder, d.number("GPU.Usage.Encoder", "Codificación de vídeo", Unit::Percent)),
                (Decoder, d.number("GPU.Usage.Decoder", "Decodificación de vídeo", Unit::Percent)),
                (MemoryUsed, d.number("GPU.Memory.Used", "VRAM utilizada", Unit::Byte)),
                (MemoryFree, d.number("GPU.Memory.Free", "VRAM disponible", Unit::Byte)),
                (MemoryTotal, d.number("GPU.Memory.Total", "VRAM total", Unit::Byte)),
                (PowerLimited, d.typed("GPU.Limit.Power", "Limitada por potencia", Unit::None, ValueType::Flag)),
                (ThermalLimited, d.typed("GPU.Limit.Thermal", "Limitada por temperatura", Unit::None, ValueType::Flag)),
            ];
            for f in 0..fans {
                list.push((FanRpm(f), d.number(format!("GPU.Fan.{f}.Speed"), format!("Ventilador {f}"), Unit::Rpm)));
                list.push((
                    FanPercent(f),
                    d.number(format!("GPU.Fan.{f}.Percent"), format!("Ventilador {f}"), Unit::Percent),
                ));
            }
            for (m, s) in list {
                if api.read(dev, m) == Err(NOT_SUPPORTED) {
                    out.unsupported(s);
                } else {
                    self.sensors.push((dev, m, out.sensor(s)));
                }
            }
            // NVML no publica estos datos en GeForce.
            out.unsupported(d.number("GPU.Temperature.HotSpot", "Punto más caliente", Unit::Celsius));
            out.unsupported(d.number("GPU.Voltage", "Voltaje", Unit::Volt));
            out.devices.push(DeviceInfo {
                id,
                category: Category::Gpu,
                name,
                vendor: Some("NVIDIA".into()),
                properties: vec![],
                rank: 0,
            });
        }
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let api = self.api.as_ref().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        for (dev, m, s) in &self.sensors {
            match api.read(*dev, *m) {
                Ok(r) => out.push(*s, r),
                Err(c) if GPU_LOST.contains(&c.0) => return Err(ProviderError::DeviceLost(api.message(c))),
                Err(NOT_SUPPORTED) => out.push(*s, Reading::SensorUnavailable),
                Err(_) => out.push(*s, Reading::TemporaryFailure),
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.sensors.clear();
        if let Some(a) = self.api.as_ref().filter(|_| std::mem::take(&mut self.initialised)) {
            // SAFETY: emparejada con nvmlInit; ya no quedan identificadores en uso.
            unsafe { (a.shutdown)() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_structs_match_nvml_h() {
        assert_eq!(version::<MemoryV2>(2), 40 | 2 << 24);
        assert_eq!(version::<FanRpm>(1), 12 | 1 << 24);
        assert_eq!((size_of::<Pci>(), size_of::<FieldValue>()), (68, 40));
    }
}
