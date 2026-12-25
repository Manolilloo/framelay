//! Datos que cualquier driver WDDM moderno entrega a Windows. Respaldo común a todos los fabricantes.

use crate::util::{Describe, Library, from_wide};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{ffi::c_void, time::Duration};

pub const ID: &str = "windows-d3dkmt";
const GROUP: PollGroup = PollGroup("gpu-wddm");

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AdapterInfo {
    handle: u32,
    luid: [u32; 2],
    sources: u32,
    precise: i32,
}

#[repr(C)]
struct EnumAdapters2 {
    count: u32,
    adapters: *mut AdapterInfo,
}

#[repr(C)]
struct QueryInfo {
    handle: u32,
    kind: i32,
    data: *mut c_void,
    size: u32,
}

/// Datos planos de enteros: cualquier patrón de bits es válido.
trait Plain: Copy {
    const KIND: i32;
}

macro_rules! plain {
    ($($n:ident = $k:literal { $($f:ident : $t:ty),* $(,)? })*) => {$(
        #[repr(C)] #[derive(Clone, Copy)] #[allow(dead_code)]
        struct $n { $($f: $t),* }
        impl Plain for $n { const KIND: i32 = $k; }
    )*};
}

plain! {
    Segments = 3 { dedicated: u64, dedicated_system: u64, shared: u64 }
    Address = 6 { bus: u32, device: u32, function: u32 }
    Registry = 8 { adapter: [u16; 260], bios: [u16; 260], dac: [u16; 260], chip: [u16; 260] }
    Type = 15 { bits: u32 }
    PerfData = 62 {
        index: u32, memory_hz: u64, max_memory_hz: u64, max_memory_oc_hz: u64, memory_bandwidth: u64,
        pcie_bandwidth: u64, fan_rpm: u32, power: u32, temperature: u32, power_override: u8,
    }
    PerfCaps = 63 {
        index: u32, max_memory_bandwidth: u64, max_pcie_bandwidth: u64, max_fan_rpm: u32,
        temperature_max: u32, temperature_warning: u32,
    }
}

type Call<T> = unsafe extern "system" fn(*mut T) -> i32;

pub struct Kmt {
    query: Call<QueryInfo>,
    close: Call<u32>,
    enumerate: Call<EnumAdapters2>,
    _lib: Library,
}

pub struct Adapter {
    handle: u32,
    pub luid: [u32; 2],
    pub id: DeviceId,
    pub name: String,
    pub vram: Option<u64>,
}

pub fn vendor(name: &str) -> Option<String> {
    let n = name.to_ascii_uppercase();
    [("NVIDIA", "NVIDIA"), ("AMD", "AMD"), ("RADEON", "AMD"), ("INTEL", "Intel")]
        .into_iter()
        .find(|(k, _)| n.contains(k))
        .map(|(_, v)| v.into())
}

impl Kmt {
    pub fn load() -> Option<Self> {
        let lib = Library::system("gdi32.dll")?;
        // SAFETY: firmas NTSTATUS APIENTRY f(struct*) documentadas en d3dkmthk.h.
        unsafe {
            Some(Self {
                query: lib.get(c"D3DKMTQueryAdapterInfo")?,
                close: lib.get(c"D3DKMTCloseAdapter")?,
                enumerate: lib.get(c"D3DKMTEnumAdapters2")?,
                _lib: lib,
            })
        }
    }

    fn get<T: Plain>(&self, handle: u32) -> Option<T> {
        // SAFETY: `Plain` admite ceros, y el tamaño indicado es el real.
        unsafe {
            let mut v: T = std::mem::zeroed();
            let mut q = QueryInfo { handle, kind: T::KIND, data: (&raw mut v).cast(), size: size_of::<T>() as u32 };
            ((self.query)(&mut q) >= 0).then_some(v)
        }
    }

    pub fn close(&self, a: &Adapter) {
        let mut h = a.handle;
        // SAFETY: identificador abierto por `adapters`.
        unsafe { (self.close)(&mut h) };
    }

    /// GPU físicas. Un monitor virtual puede exponer otra vez la misma GPU sin nombre:
    /// se conserva una entrada por dirección PCI, con preferencia por la que tiene nombre.
    pub fn adapters(&self) -> Vec<Adapter> {
        let mut raw = [AdapterInfo::default(); 64];
        let mut e = EnumAdapters2 { count: raw.len() as u32, adapters: raw.as_mut_ptr() };
        // SAFETY: `count` indica la capacidad real de `raw`.
        if unsafe { (self.enumerate)(&mut e) } < 0 {
            return vec![];
        }
        let mut out: Vec<Adapter> = vec![];
        for r in &raw[..(e.count as usize).min(raw.len())] {
            let software = self.get::<Type>(r.handle).is_none_or(|t| t.bits & 0b100 != 0);
            let name = self.get::<Registry>(r.handle).map(|n| from_wide(&n.adapter)).unwrap_or_default();
            let a = Adapter {
                handle: r.handle,
                luid: r.luid,
                id: self
                    .get::<Address>(r.handle)
                    .map_or(DeviceId::new(""), |p| DeviceId::pci(p.bus, p.device, p.function)),
                name,
                vram: self.get::<Segments>(r.handle).map(|s| s.dedicated).filter(|v| *v > 0),
            };
            if software || a.id.0.is_empty() || a.name.is_empty() || out.iter().any(|o| o.id == a.id) {
                self.close(&a);
            } else {
                out.push(a);
            }
        }
        out
    }
}

#[derive(Default)]
pub struct D3dkmt {
    kmt: Option<Kmt>,
    gpus: Vec<(Adapter, Sensors)>,
}

struct Sensors {
    temperature: Option<SensorIdx>,
    fan: Option<SensorIdx>,
    power: Option<SensorIdx>,
    memory: Option<SensorIdx>,
}

impl Sensors {
    fn any(&self) -> bool {
        [self.temperature, self.fan, self.power, self.memory].iter().any(Option::is_some)
    }
}

impl Provider for D3dkmt {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 40,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(GROUP, 1000, 250)],
            call_timeout: Duration::from_secs(5),
        }
    }

    fn probe(&mut self) -> Compatibility {
        self.kmt = Kmt::load();
        if self.kmt.is_some() {
            Compatibility::Compatible
        } else {
            Compatibility::NotCompatible("Windows no ofrece D3DKMT".into())
        }
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let k = self.kmt.as_ref().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        let mut out = Discovery::default();
        for a in k.adapters() {
            let p = k.get::<PerfData>(a.handle);
            let c = k.get::<PerfCaps>(a.handle);
            let d = Describe { device: &a.id, category: Category::Gpu, group: GROUP };
            let mut one = |ok: bool, s: SensorDescriptor| {
                if ok {
                    Some(out.sensor(s))
                } else {
                    out.unsupported(s);
                    None
                }
            };
            let some = |f: fn(&PerfData) -> u64| p.as_ref().is_some_and(|p| f(p) > 0);
            let s = Sensors {
                temperature: one(
                    some(|p| p.temperature.into()),
                    d.number("GPU.Temperature.Core", "Temperatura", Unit::Celsius),
                ),
                // Un ventilador parado da 0 RPM; un máximo de 0 significa que no hay ventilador.
                fan: one(
                    some(|p| p.fan_rpm.into()) || c.is_some_and(|c| c.max_fan_rpm > 0),
                    d.number("GPU.Fan.0.Speed", "Ventilador 0", Unit::Rpm),
                ),
                power: one(
                    some(|p| p.power.into()),
                    d.number("GPU.Power.AdapterPercent", "Potencia según WDDM (no equivale al límite)", Unit::Percent),
                ),
                memory: one(
                    some(|p| p.memory_hz),
                    d.number("GPU.Clock.Memory", "Frecuencia de memoria", Unit::Megahertz),
                ),
            };
            let mut properties = vec![];
            if let Some(v) = a.vram {
                properties.push(("Memoria dedicada".into(), format!("{:.1} GiB", v as f64 / (1u64 << 30) as f64)));
            }
            out.devices.push(DeviceInfo {
                id: a.id.clone(),
                category: Category::Gpu,
                name: a.name.clone(),
                vendor: vendor(&a.name),
                properties,
                rank: a.vram.unwrap_or(0),
            });
            self.gpus.push((a, s));
        }
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let k = self.kmt.as_ref().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        // Una GPU sin ninguno de estos datos no se consulta: su error se tomaría por una pérdida.
        for (a, s) in self.gpus.iter().filter(|(_, s)| s.any()) {
            let p = k.get::<PerfData>(a.handle).ok_or_else(|| ProviderError::DeviceLost(a.name.clone()))?;
            let nonzero = |v: f64| if v > 0.0 { Reading::number(v) } else { Reading::SensorUnavailable };
            for (i, r) in [
                (s.temperature, nonzero(p.temperature as f64 / 10.0)),
                (s.fan, Reading::number(p.fan_rpm as f64)),
                (s.power, Reading::number(p.power as f64 / 10.0)),
                (s.memory, nonzero(p.memory_hz as f64 / 1e6)),
            ] {
                if let Some(i) = i {
                    out.push(i, r);
                }
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(k) = &self.kmt {
            self.gpus.drain(..).for_each(|(a, _)| k.close(&a));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gpu_without_data_does_not_hide_the_others() {
        let mut p = D3dkmt { kmt: Kmt::load(), gpus: vec![] };
        // Un identificador nulo falla siempre, como un driver que no ofrece estos datos.
        let gpu = || Adapter { handle: 0, luid: [0; 2], id: DeviceId::pci(9, 0, 0), name: "X".into(), vram: None };
        let none = || Sensors { temperature: None, fan: None, power: None, memory: None };
        p.gpus.push((gpu(), none()));
        assert!(p.poll(GROUP, &mut SampleSink::default()).is_ok());
        // Si antes daba datos, sí es una pérdida.
        p.gpus.push((gpu(), Sensors { fan: Some(SensorIdx(0)), ..none() }));
        assert!(matches!(p.poll(GROUP, &mut SampleSink::default()), Err(ProviderError::DeviceLost(_))));
    }
}
