//! GPU Intel mediante Intel Graphics Control Library, cargada desde el driver instalado.
//! Solo usa funciones de consulta, y solo si hay una GPU Intel: así lo exige su licencia.
//!
//! NO PROBADO CON HARDWARE REAL. Las estructuras se comparan con la cabecera oficial mediante
//! una DLL simulada (`tools/verify/igcl_stub.ps1`).

use crate::{
    adlx::has_gpu_from,
    d3dkmt::Kmt,
    util::{Describe, Library, power_name},
};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{collections::HashMap, ffi::c_void, ptr::null_mut, time::Duration};

pub const ID: &str = "intel-igcl";
const GROUP: PollGroup = PollGroup("gpu-igcl");

const UNSUPPORTED_VERSION: i32 = 0x4000_0009;
const DEVICE_LOST: [i32; 3] = [0x4000_0003, 0x4000_0024, 0x4000_0027];
const INTEGRATED: u32 = 1;
/// Con más tiempo entre lecturas, la media ya no describe el momento actual.
const MAX_GAP: f64 = 5.0;

type H = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct InitArgs {
    size: u32,
    version: u8,
    app_version: u32,
    flags: u32,
    supported_version: u32,
    uid: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Properties {
    size: u32,
    version: u8,
    device_id: *mut c_void,
    device_id_size: u32,
    device_type: i32,
    functions: u32,
    driver_version: u64,
    firmware: [u64; 3],
    pci_vendor: u32,
    pci_device: u32,
    revision: u32,
    eus: u32,
    sub_slices: u32,
    slices: u32,
    name: [u8; 100],
    adapter_flags: u32,
    frequency: u32,
    subsystem: [u16; 2],
    bdf: [u8; 3],
    xe_cores: u32,
    reserved: [u8; 108],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Psu {
    supported: u8,
    kind: i32,
    energy: Item,
    voltage: Item,
}

/// `ctl_oc_telemetry_item_t` con su disposición exacta: 24 bytes y el valor en el 16.
#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
struct Item {
    supported: u8,
    unit: i32,
    kind: i32,
    _pad: u32,
    value: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Telemetry {
    size: u32,
    version: u8,
    time: Item,
    gpu_energy: Item,
    gpu_voltage: Item,
    gpu_clock: Item,
    gpu_temperature: Item,
    global_activity: Item,
    render_activity: Item,
    media_activity: Item,
    /// Potencia, temperatura, corriente, voltaje, uso.
    gpu_limited: [u8; 5],
    vram_energy: Item,
    vram_voltage: Item,
    vram_clock: Item,
    vram_effective: Item,
    vram_read: Item,
    vram_write: Item,
    vram_temperature: Item,
    vram_limited: [u8; 5],
    card_energy: Item,
    psu: [Psu; 5],
    fans: [Item; 5],
    rest: [Item; 9],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MemoryState {
    size: u32,
    version: u8,
    free: u64,
    total: u64,
}

struct Api {
    init: unsafe extern "C" fn(*mut InitArgs, *mut H) -> i32,
    close: unsafe extern "C" fn(H) -> i32,
    devices: unsafe extern "C" fn(H, *mut u32, *mut H) -> i32,
    properties: unsafe extern "C" fn(H, *mut Properties) -> i32,
    telemetry: unsafe extern "C" fn(H, *mut Telemetry) -> i32,
    modules: Option<unsafe extern "C" fn(H, *mut u32, *mut H) -> i32>,
    memory: Option<unsafe extern "C" fn(H, *mut MemoryState) -> i32>,
    _lib: Library,
}

impl Api {
    fn from(l: Library) -> Option<Self> {
        // SAFETY: firmas de igcl_api.h.
        unsafe {
            Some(Self {
                init: l.get(c"ctlInit")?,
                close: l.get(c"ctlClose")?,
                devices: l.get(c"ctlEnumerateDevices")?,
                properties: l.get(c"ctlGetDeviceProperties")?,
                telemetry: l.get(c"ctlPowerTelemetryGet")?,
                modules: l.get(c"ctlEnumMemoryModules"),
                memory: l.get(c"ctlMemoryGetState"),
                _lib: l,
            })
        }
    }

    fn list(&self, f: unsafe extern "C" fn(H, *mut u32, *mut H) -> i32, of: H) -> Result<Vec<H>, i32> {
        let mut n = 0;
        // SAFETY: primero se pide la cantidad y después se entrega sitio para esa cantidad.
        unsafe {
            check(f(of, &mut n, null_mut()))?;
            let mut v = vec![null_mut(); n as usize];
            if n > 0 {
                check(f(of, &mut n, v.as_mut_ptr()))?;
            }
            v.truncate(n as usize);
            Ok(v)
        }
    }

    fn read(&self, d: H, version: u8) -> Result<Telemetry, i32> {
        let mut t = Telemetry { size: size_of::<Telemetry>() as u32, version, ..Default::default() };
        // SAFETY: estructura con su tamaño declarado.
        check(unsafe { (self.telemetry)(d, &mut t) }).map(|_| t)
    }

    /// Memoria libre y total.
    fn vram(&self, modules: &[H]) -> Option<(u64, u64)> {
        let f = self.memory?;
        let mut sum = (0, 0);
        for m in modules {
            let mut s = MemoryState { size: size_of::<MemoryState>() as u32, ..Default::default() };
            // SAFETY: estructura con su tamaño declarado.
            check(unsafe { f(*m, &mut s) }).ok()?;
            sum = (sum.0 + s.free, sum.1 + s.total);
        }
        (sum.1 > 0).then_some(sum)
    }
}

fn check(r: i32) -> Result<(), i32> {
    // Por debajo de 0xFFFF son variantes de éxito.
    if (0..0xffff).contains(&r) { Ok(()) } else { Err(r) }
}

impl Item {
    /// Valor en la unidad base. `None` si no se admite o viene en una unidad inesperada.
    fn get(&self, want: Unit) -> Option<f64> {
        if self.supported == 0 {
            return None;
        }
        let b = self.value;
        let v = match self.kind {
            0 => b[0] as i8 as f64,
            1 => b[0] as f64,
            2 => i16::from_le_bytes([b[0], b[1]]) as f64,
            3 => u16::from_le_bytes([b[0], b[1]]) as f64,
            4 => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            5 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            6 => i64::from_le_bytes(b) as f64,
            7 => u64::from_le_bytes(b) as f64,
            8 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            9 => f64::from_le_bytes(b),
            _ => return None,
        };
        let scale = match (want, self.unit) {
            (Unit::Megahertz, 0) | (Unit::Volt, 3) | (Unit::Celsius, 5) | (Unit::Rpm, 9) => 1.0,
            (Unit::Volt, 13) => 0.001,
            // Contadores: julios (energía) y segundos (actividad y reloj).
            (Unit::None, 6 | 7) => 1.0,
            _ => return None,
        };
        Some(v * scale).filter(|v| v.is_finite())
    }
}

/// Variación por segundo entre dos lecturas, según el reloj de la propia GPU.
fn rate(prev: Option<&Telemetry>, now: &Telemetry, f: fn(&Telemetry) -> &Item) -> Option<f64> {
    let p = prev?;
    let dt = now.time.get(Unit::None)? - p.time.get(Unit::None)?;
    let dv = f(now).get(Unit::None)? - f(p).get(Unit::None)?;
    // Un contador que retrocede se ha reiniciado.
    (dt > 0.0 && dt <= MAX_GAP && dv >= 0.0).then_some(dv / dt)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Metric {
    Temperature,
    MemoryTemperature,
    Clock,
    MemoryClock,
    Voltage,
    BoardPower,
    ChipPower,
    Usage,
    Render,
    Media,
    Fan(usize),
    PowerLimited,
    ThermalLimited,
    MemoryUsed,
    MemoryFree,
    MemoryTotal,
}

impl Metric {
    fn supported(self, t: &Telemetry, vram: bool) -> bool {
        let on = |i: &Item, u| i.get(u).is_some();
        let counter = |i| on(i, Unit::None) && on(&t.time, Unit::None);
        match self {
            Self::BoardPower => counter(&t.card_energy),
            Self::ChipPower => counter(&t.gpu_energy),
            Self::Usage => counter(&t.global_activity),
            Self::Render => counter(&t.render_activity),
            Self::Media => counter(&t.media_activity),
            Self::PowerLimited | Self::ThermalLimited => true,
            Self::MemoryUsed | Self::MemoryFree | Self::MemoryTotal => vram,
            _ => self.value(None, t, None).is_some(),
        }
    }

    fn value(self, prev: Option<&Telemetry>, t: &Telemetry, vram: Option<(u64, u64)>) -> Option<Reading> {
        let percent = |f| rate(prev, t, f).map(|v| (v * 100.0).min(100.0));
        let n = match self {
            Self::Temperature => t.gpu_temperature.get(Unit::Celsius),
            Self::MemoryTemperature => t.vram_temperature.get(Unit::Celsius),
            Self::Clock => t.gpu_clock.get(Unit::Megahertz),
            Self::MemoryClock => t.vram_clock.get(Unit::Megahertz),
            Self::Voltage => t.gpu_voltage.get(Unit::Volt),
            Self::BoardPower => rate(prev, t, |t| &t.card_energy),
            Self::ChipPower => rate(prev, t, |t| &t.gpu_energy),
            Self::Usage => percent(|t| &t.global_activity),
            Self::Render => percent(|t| &t.render_activity),
            Self::Media => percent(|t| &t.media_activity),
            Self::Fan(i) => t.fans[i].get(Unit::Rpm),
            Self::PowerLimited => return Some(Reading::flag(t.gpu_limited[0] != 0)),
            Self::ThermalLimited => return Some(Reading::flag(t.gpu_limited[1] != 0)),
            Self::MemoryUsed => vram.map(|(f, t)| t.saturating_sub(f) as f64),
            Self::MemoryFree => vram.map(|(f, _)| f as f64),
            Self::MemoryTotal => vram.map(|(_, t)| t as f64),
        };
        n.map(Reading::number)
    }
}

struct Gpu {
    handle: H,
    name: String,
    version: u8,
    modules: Vec<H>,
    sensors: Vec<(Metric, SensorIdx)>,
    last: Option<Telemetry>,
}

/// GPU según Windows, por su identificador local: dirección PCI, nombre y memoria.
type Known = HashMap<[u32; 2], (DeviceId, String, u64)>;

fn known() -> Known {
    let Some(k) = Kmt::load() else { return Known::new() };
    let all = k.adapters();
    all.iter().for_each(|a| k.close(a));
    all.into_iter().map(|a| (a.luid, (a.id, a.name, a.vram.unwrap_or(0)))).collect()
}

#[derive(Default)]
pub struct Igcl {
    api: Option<Api>,
    session: Option<H>,
    known: Known,
    gpus: Vec<Gpu>,
}

impl Provider for Igcl {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 90,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(GROUP, 1000, 250)],
            call_timeout: Duration::from_secs(10),
        }
    }

    fn probe(&mut self) -> Compatibility {
        if !has_gpu_from("Intel") {
            return Compatibility::NotCompatible("no hay ninguna GPU Intel".into());
        }
        self.api = Library::system("ControlLib.dll").and_then(Api::from);
        self.known = known();
        if self.api.is_some() {
            Compatibility::Compatible
        } else {
            Compatibility::NotCompatible("el driver de Intel no incluye IGCL".into())
        }
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let api = self.api.as_ref().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        let fail = |w: &'static str| move |c: i32| ProviderError::Fatal(format!("{w} (código {c:#x})"));
        let mut a = InitArgs {
            size: size_of::<InitArgs>() as u32,
            version: 0,
            app_version: 1 << 16 | 1,
            flags: 0,
            supported_version: 0,
            uid: [0; 4],
        };
        let mut h = null_mut();
        // SAFETY: estructura con su tamaño y destino válido.
        check(unsafe { (api.init)(&mut a, &mut h) }).map_err(fail("IGCL no se inicia"))?;
        self.session = Some(h);
        let mut out = Discovery::default();
        for dev in api.list(api.devices, h).map_err(fail("sin lista de GPU"))? {
            let mut luid = [0u32; 2];
            // SAFETY: solo contiene enteros y un puntero que se rellena a continuación.
            let mut p: Properties = unsafe { std::mem::zeroed() };
            p.size = size_of::<Properties>() as u32;
            p.device_id = luid.as_mut_ptr().cast();
            p.device_id_size = size_of_val(&luid) as u32;
            // SAFETY: estructura con su tamaño y sitio para el identificador local de 8 bytes.
            check(unsafe { (api.properties)(dev, &mut p) }).map_err(fail("GPU ilegible"))?;
            let Some((id, name, vram)) = self.known.get(&luid).cloned() else { continue };
            let read = |v| api.read(dev, v).map(|t| (v, t));
            let (version, t) = read(1)
                .or_else(|c| if c == UNSUPPORTED_VERSION { read(0) } else { Err(c) })
                .map_err(fail("sin telemetría"))?;
            let modules = api.modules.and_then(|f| api.list(f, dev).ok()).unwrap_or_default();
            let has_vram = api.vram(&modules).is_some();
            let d = Describe { device: &id, category: Category::Gpu, group: GROUP };
            use Metric::*;
            let board = BoardPower.supported(&t, false);
            // En una GPU integrada la energía y el voltaje pueden ser del procesador entero, como
            // ocurre con AMD. Sin hardware donde comprobarlo, no se publican.
            let shared = |m| p.adapter_flags & INTEGRATED != 0 && matches!(m, BoardPower | ChipPower | Voltage);
            let mut list = vec![
                (Temperature, d.number("GPU.Temperature.Core", "Temperatura", Unit::Celsius)),
                (MemoryTemperature, d.number("GPU.Temperature.Memory", "Temperatura de memoria", Unit::Celsius)),
                (Clock, d.number("GPU.Clock.Core", "Frecuencia del núcleo", Unit::Megahertz)),
                (MemoryClock, d.number("GPU.Clock.Memory", "Frecuencia de memoria", Unit::Megahertz)),
                (Voltage, d.number("GPU.Voltage", "Voltaje", Unit::Volt)),
                (if board { BoardPower } else { ChipPower }, d.number("GPU.Power", power_name(board), Unit::Watt)),
                (ChipPower, d.number("GPU.Power.Chip", "Consumo del chip", Unit::Watt)),
                (Usage, d.number("GPU.Usage.Total", "Uso", Unit::Percent)),
                (Render, d.number("GPU.Usage.3D", "3D y cómputo", Unit::Percent)),
                (Media, d.number("GPU.Usage.Media", "Vídeo", Unit::Percent)),
                (PowerLimited, d.typed("GPU.Limit.Power", "Limitada por potencia", Unit::None, ValueType::Flag)),
                (ThermalLimited, d.typed("GPU.Limit.Thermal", "Limitada por temperatura", Unit::None, ValueType::Flag)),
                (MemoryUsed, d.number("GPU.Memory.Used", "VRAM utilizada", Unit::Byte)),
                (MemoryFree, d.number("GPU.Memory.Free", "VRAM disponible", Unit::Byte)),
                (MemoryTotal, d.number("GPU.Memory.Total", "VRAM total", Unit::Byte)),
            ];
            for i in (0..t.fans.len()).filter(|i| Fan(*i).supported(&t, false)) {
                list.push((Fan(i), d.number(format!("GPU.Fan.{i}.Speed"), format!("Ventilador {i}"), Unit::Rpm)));
            }
            let mut sensors = vec![];
            for (m, s) in list {
                if m.supported(&t, has_vram) && !shared(m) {
                    sensors.push((m, out.sensor(s)));
                } else {
                    out.unsupported(s);
                }
            }
            out.devices.push(DeviceInfo {
                id,
                category: Category::Gpu,
                name: name.clone(),
                vendor: Some("Intel".into()),
                properties: vec![],
                rank: vram,
            });
            self.gpus.push(Gpu { handle: dev, name, version, modules, sensors, last: Some(t) });
        }
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let api = self.api.as_ref().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        for g in &mut self.gpus {
            let t = api.read(g.handle, g.version).map_err(|c| {
                if DEVICE_LOST.contains(&c) {
                    ProviderError::DeviceLost(g.name.clone())
                } else {
                    ProviderError::Transient(format!("IGCL: código {c:#x}"))
                }
            })?;
            let vram = api.vram(&g.modules);
            for (m, s) in &g.sensors {
                out.push(*s, m.value(g.last.as_ref(), &t, vram).unwrap_or(Reading::SensorUnavailable));
            }
            g.last = Some(t);
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.gpus.clear();
        if let (Some(h), Some(a)) = (self.session.take(), &self.api) {
            // SAFETY: emparejado con `ctlInit`.
            unsafe { (a.close)(h) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    fn item(unit: i32, v: f64) -> Item {
        Item { supported: 1, unit, kind: 9, _pad: 0, value: v.to_le_bytes() }
    }

    fn telemetry(time: f64, joules: f64, busy: f64) -> Telemetry {
        Telemetry {
            time: item(7, time),
            card_energy: item(6, joules),
            global_activity: item(7, busy),
            ..Default::default()
        }
    }

    #[test]
    fn power_and_usage_come_from_counters() {
        let (a, b) = (telemetry(10.0, 1000.0, 5.0), telemetry(12.0, 1300.0, 6.0));
        let get = |m: Metric, p, t| m.value(p, t, None).and_then(|r| r.as_number());
        assert_eq!(get(Metric::BoardPower, Some(&a), &b), Some(150.0));
        assert_eq!(get(Metric::Usage, Some(&a), &b), Some(50.0));
        assert_eq!(get(Metric::BoardPower, None, &b), None, "una sola lectura no da potencia");
        assert_eq!(get(Metric::BoardPower, Some(&b), &a), None, "contador reiniciado");
        assert_eq!(get(Metric::BoardPower, Some(&a), &a), None);
        assert_eq!(get(Metric::Usage, Some(&a), &telemetry(99.0, 2000.0, 9.0)), None, "tras una pausa larga");
    }

    #[test]
    fn units_and_types_are_checked() {
        assert_eq!(item(13, 500.0).get(Unit::Volt), Some(0.5));
        assert_eq!(item(0, 950.0).get(Unit::Volt), None, "unidad inesperada");
        assert_eq!(Item { supported: 0, ..item(3, 1.0) }.get(Unit::Volt), None);
        assert_eq!(Item { kind: 10, ..item(3, 1.0) }.get(Unit::Volt), None);
        assert_eq!(item(3, f64::NAN).get(Unit::Volt), None);
        let int = |kind, b: [u8; 8]| Item { supported: 1, unit: 5, kind, _pad: 0, value: b }.get(Unit::Celsius);
        assert_eq!(int(0, [0xff; 8]), Some(-1.0));
        assert_eq!(int(5, [64, 0, 0, 0, 9, 9, 9, 9]), Some(64.0));
    }

    /// Los valores los imprime un programa en C compilado con la cabecera de Intel.
    #[test]
    fn layout_matches_the_official_header() {
        let Ok(text) = std::env::var("FRAMELAY_IGCL_LAYOUT") else { return };
        let ours = [
            ("init", size_of::<InitArgs>()),
            ("init.flags", offset_of!(InitArgs, flags)),
            ("properties", size_of::<Properties>()),
            ("properties.driver", offset_of!(Properties, driver_version)),
            ("properties.name", offset_of!(Properties, name)),
            ("properties.bdf", offset_of!(Properties, bdf)),
            ("telemetry", size_of::<Telemetry>()),
            ("telemetry.limited", offset_of!(Telemetry, gpu_limited)),
            ("telemetry.vram_temperature", offset_of!(Telemetry, vram_temperature)),
            ("telemetry.card", offset_of!(Telemetry, card_energy)),
            ("telemetry.fans", offset_of!(Telemetry, fans)),
            ("memory", size_of::<MemoryState>()),
            ("memory.total", offset_of!(MemoryState, total)),
        ];
        let ours: Vec<_> = ours.iter().map(|(n, v)| format!("{n}={v}")).collect();
        assert_eq!(text.split_whitespace().collect::<Vec<_>>(), ours);
    }

    /// Ejecuta el proveedor entero contra la DLL simulada.
    #[test]
    fn full_provider_against_the_stub() {
        let Ok(path) = std::env::var("FRAMELAY_IGCL_STUB") else { return };
        let id = DeviceId::pci(3, 0, 0);
        let mut p = Igcl {
            api: Api::from(Library::for_test(&path)),
            known: [([7, 1], (id.clone(), "Intel simulada".into(), 1))].into(),
            ..Default::default()
        };
        let found = p.start().unwrap();
        assert_eq!((found.devices.len(), &found.devices[0].id), (1, &id));
        std::thread::sleep(Duration::from_millis(5));
        let mut sink = SampleSink::default();
        p.poll(GROUP, &mut sink).unwrap();
        let got: HashMap<_, _> = sink.drain().map(|(i, r)| (found.sensors[i.0 as usize].0.metric.clone(), r)).collect();
        for (m, v) in [
            ("GPU.Temperature.Core", 61.0),
            ("GPU.Clock.Core", 2400.0),
            ("GPU.Voltage", 0.9),
            ("GPU.Power", 150.0),
            ("GPU.Power.Chip", 100.0),
            ("GPU.Usage.Total", 50.0),
            ("GPU.Fan.1.Speed", 1200.0),
            ("GPU.Memory.Used", 3e9),
            ("GPU.Memory.Total", 12e9),
        ] {
            let g = got[m].as_number().unwrap_or_else(|| panic!("{m}: {:?}", got[m]));
            assert!((g - v).abs() < 1e-6 * v, "{m}: {g}");
        }
        assert_eq!(got["GPU.Limit.Power"], Reading::flag(true));
        assert_eq!(got["GPU.Limit.Thermal"], Reading::flag(false));
        assert!(!got.contains_key("GPU.Fan.0.Speed"), "ventilador no admitido");
        p.stop();
    }
}
