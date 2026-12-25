//! GPU AMD mediante ADLX, cargada desde el driver instalado. Solo usa funciones de consulta.
//!
//! ADLX expone interfaces con tabla de funciones. Las posiciones salen de las cabeceras C
//! oficiales (ADLX 2.0, MIT); solo se añaden funciones al final, así que valen para la 1.x.

use crate::{
    d3dkmt::{Kmt, vendor},
    util::{Describe, Library, power_name, wide},
};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{
    ffi::{CStr, c_char, c_void},
    ptr::null_mut,
    sync::Mutex,
    time::Duration,
};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DRP_ADDRESS, CM_DRP_BUSNUMBER, CM_Get_DevNode_Registry_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
    CR_SUCCESS,
};

pub const ID: &str = "amd-adlx";
const GROUP: PollGroup = PollGroup("gpu-adlx");

/// Versión de las cabeceras con las que se escribió este código: 2.0.0.125.
const KNOWN_VERSION: u64 = 2 << 48 | 125;

type Out<T> = unsafe extern "system" fn(*mut c_void, *mut T) -> i32;
type Out2<T> = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut T) -> i32;

/// Posiciones en las tablas de cada interfaz.
mod slot {
    pub const RELEASE: usize = 1;
    pub const QUERY_INTERFACE: usize = 2;
    pub const SYSTEM_GPUS: usize = 1;
    pub const SYSTEM_PERFORMANCE: usize = 9;
    pub const LIST_SIZE: usize = 3;
    pub const LIST_AT_GPU: usize = 11;
    pub const GPU_TYPE: usize = 5;
    pub const GPU_NAME: usize = 7;
    pub const GPU_PNP: usize = 9;
    pub const GPU_VRAM_MB: usize = 11;
    pub const PERFORMANCE_CURRENT: usize = 18;
    pub const PERFORMANCE_SUPPORTED: usize = 21;
}

#[derive(Debug, PartialEq)]
struct Code(i32);
const GPU_INACTIVE: Code = Code(14);

fn check(r: i32) -> Result<(), Code> {
    // 0: correcto; 1 y 2: ya estaba activo o inicializado.
    if (0..=2).contains(&r) { Ok(()) } else { Err(Code(r)) }
}

/// Función número `i` de la tabla del objeto.
///
/// # Safety
/// `obj` debe ser un objeto ADLX vivo y `F` la firma exacta de esa posición.
unsafe fn method<F: Copy>(obj: *mut c_void, i: usize) -> F {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: lo garantiza quien llama.
    unsafe {
        let table = *(obj as *const *const usize);
        std::mem::transmute_copy(&*table.add(i))
    }
}

/// Referencia propia a una interfaz con contador. Se libera al soltarla.
struct Object(*mut c_void);

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: referencia propia; `Release` ocupa la misma posición en todas las interfaces con contador.
        unsafe { method::<unsafe extern "system" fn(*mut c_void) -> i32>(self.0, slot::RELEASE)(self.0) };
    }
}

impl Object {
    fn from(r: i32, p: *mut c_void) -> Result<Self, Code> {
        check(r)?;
        if p.is_null() { Err(Code(-1)) } else { Ok(Self(p)) }
    }

    /// # Safety
    /// La posición `i` debe tener la firma `f(this, T*)`.
    unsafe fn get<T>(&self, i: usize, zero: T) -> Result<T, Code> {
        let mut v = zero;
        // SAFETY: objeto vivo y destino válido; la firma la garantiza quien llama.
        check(unsafe { method::<Out<T>>(self.0, i)(self.0, &mut v) }).map(|_| v)
    }

    /// Interfaz más nueva del mismo objeto, si el driver la tiene.
    fn cast(&self, name: &str) -> Option<Self> {
        type F = unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> i32;
        let (n, mut p) = (wide(name), null_mut());
        // SAFETY: cadena terminada en nulo y destino válido.
        let r = unsafe { method::<F>(self.0, slot::QUERY_INTERFACE)(self.0, n.as_ptr(), &mut p) };
        Self::from(r, p).ok()
    }

    /// # Safety
    /// La posición `i` debe tener la firma `f(this, const char**)`.
    unsafe fn text(&self, i: usize) -> Option<String> {
        // SAFETY: ADLX devuelve una cadena que vive tanto como el objeto; se copia aquí.
        unsafe {
            let p = self.get(i, std::ptr::null::<c_char>()).ok()?;
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().trim().to_owned())
        }
    }
}

/// Tipo con el que ADLX entrega cada valor.
#[derive(Clone, Copy)]
enum Kind {
    /// Real, tal cual.
    Real,
    /// Entero multiplicado por un factor.
    Scaled(f64),
}

struct Metric {
    /// Posición de `IsSupported…` y del valor.
    support: usize,
    value: usize,
    kind: Kind,
    metric: &'static str,
    name: &'static str,
    unit: Unit,
}

const fn m(support: usize, value: usize, kind: Kind, metric: &'static str, name: &'static str, unit: Unit) -> Metric {
    Metric { support, value, kind, metric, name, unit }
}

const ONE: Kind = Kind::Scaled(1.0);
const MIB: f64 = 1048576.0;
/// Consumo del chip y de la tarjeta entera: son magnitudes distintas y se nombran así.
const CHIP_POWER: usize = 9;
const BOARD_POWER: usize = 10;
const VOLTAGE: usize = 13;
const MEMORY_TEMPERATURE: usize = 15;
/// En las GPU integradas estos datos son del procesador entero. Comprobado con un 9800X3D: la
/// Radeon en reposo «consumía» 56–100 W, lo mismo que el paquete de la CPU.
const SHARED_WITH_CPU: [usize; 3] = [CHIP_POWER, BOARD_POWER, VOLTAGE];
const INTEGRATED: i32 = 1;

const METRICS: [Metric; 12] = [
    m(3, 4, Kind::Real, "GPU.Usage.Total", "Uso", Unit::Percent),
    m(4, 5, ONE, "GPU.Clock.Core", "Frecuencia del núcleo", Unit::Megahertz),
    m(5, 6, ONE, "GPU.Clock.Memory", "Frecuencia de memoria", Unit::Megahertz),
    m(6, 7, Kind::Real, "GPU.Temperature.Core", "Temperatura", Unit::Celsius),
    m(7, 8, Kind::Real, "GPU.Temperature.HotSpot", "Punto más caliente", Unit::Celsius),
    m(8, CHIP_POWER, Kind::Real, "GPU.Power.Chip", "Consumo del chip", Unit::Watt),
    m(9, BOARD_POWER, Kind::Real, "GPU.Power", "Consumo", Unit::Watt),
    m(10, 11, ONE, "GPU.Fan.0.Speed", "Ventilador 0", Unit::Rpm),
    m(11, 12, Kind::Scaled(MIB), "GPU.Memory.Used", "VRAM utilizada", Unit::Byte),
    m(12, VOLTAGE, Kind::Scaled(0.001), "GPU.Voltage", "Voltaje", Unit::Volt),
    m(24, 14, Kind::Real, "GPU.Temperature.Intake", "Temperatura del aire de entrada", Unit::Celsius),
    // Solo en la interfaz «1», que añade funciones al final de la anterior.
    m(25, MEMORY_TEMPERATURE, Kind::Real, "GPU.Temperature.Memory", "Temperatura de memoria", Unit::Celsius),
];

/// Dirección PCI a partir del identificador Plug and Play que da ADLX.
fn pci_id(pnp: &str) -> Option<DeviceId> {
    let (id, mut node) = (wide(pnp), 0);
    // SAFETY: cadena terminada en nulo, y destinos y tamaños válidos.
    unsafe {
        if CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
            return None;
        }
        let read = |property| {
            let (mut v, mut size) = (0u32, 4u32);
            let r = CM_Get_DevNode_Registry_PropertyW(node, property, null_mut(), (&raw mut v).cast(), &mut size, 0);
            (r == CR_SUCCESS).then_some(v)
        };
        // Windows guarda el dispositivo en los 16 bits altos y la función en los bajos.
        let (bus, address) = (read(CM_DRP_BUSNUMBER)?, read(CM_DRP_ADDRESS)?);
        Some(DeviceId::pci(bus, address >> 16, address & 0xffff))
    }
}

struct Gpu {
    object: Object,
    sensors: Vec<(&'static Metric, SensorIdx)>,
    /// La temperatura de memoria obliga a pedir la interfaz ampliada en cada lectura.
    extended: bool,
}

struct Run {
    // El orden importa: los objetos se liberan antes de terminar ADLX.
    gpus: Vec<Gpu>,
    performance: Object,
    session: Session,
    /// Tras un error, la sesión puede haberse quedado sin driver: no se reutiliza.
    failed: bool,
}

struct Session {
    terminate: unsafe extern "C" fn() -> i32,
    system: *mut c_void,
    _lib: Library,
}

/// Sesión libre, a la espera de que la fuente vuelva a arrancar. Cada vez que ADLX se inicia y se
/// cierra pierde identificadores de Windows, aunque no se use para nada: se abre lo menos posible.
static SPARE: Mutex<Option<Session>> = Mutex::new(None);

// SAFETY: ADLX no depende del hilo, y la sesión solo la usa una fuente a la vez.
unsafe impl Send for Session {}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: emparejado con una inicialización correcta y ya sin objetos vivos.
        unsafe { (self.terminate)() };
    }
}

impl Session {
    /// La sesión guardada si aún responde; si no, una nueva.
    fn get() -> Result<Self, String> {
        let spare = SPARE.lock().unwrap_or_else(|e| e.into_inner()).take();
        match spare {
            Some(s) if s.service(slot::SYSTEM_GPUS).is_ok() => Ok(s),
            other => {
                drop(other); // se cierra antes de abrir otra
                Self::open()
            }
        }
    }

    fn keep(self) {
        *SPARE.lock().unwrap_or_else(|e| e.into_inner()) = Some(self);
    }

    fn open() -> Result<Self, String> {
        type Version = unsafe extern "C" fn(*mut u64) -> i32;
        type Init = unsafe extern "C" fn(u64, *mut *mut c_void) -> i32;
        type Init2 = unsafe extern "C" fn(u64, *mut *mut c_void, *mut *mut c_void) -> i32;
        let l = Library::system("amdadlx64.dll").ok_or("no se encuentra ADLX")?;
        // SAFETY: firmas de ADLX.h.
        let (version, terminate, init, init2) = unsafe {
            (
                l.get::<Version>(c"ADLXQueryFullVersion").ok_or("ADLX incompleta")?,
                l.get(c"ADLXTerminate").ok_or("ADLX incompleta")?,
                l.get::<Init>(c"ADLXInitialize"),
                l.get::<Init2>(c"ADLXInitialize2"),
            )
        };
        let (mut own, mut system, mut mapping) = (0, null_mut(), null_mut());
        // SAFETY: destinos válidos. Se pide como mucho la versión del driver: una mayor se rechaza.
        let r = unsafe {
            version(&mut own);
            let v = own.min(KNOWN_VERSION);
            match (init2, init) {
                (Some(f), _) => f(v, &mut system, &mut mapping),
                (_, Some(f)) => f(v, &mut system),
                _ => return Err("ADLX incompleta".into()),
            }
        };
        check(r).map_err(|c| format!("ADLX no se inicia (código {})", c.0))?;
        if system.is_null() {
            return Err("ADLX no ofrece sus servicios".into());
        }
        Ok(Self { terminate, system, _lib: l })
    }

    /// Servicios del sistema. `IADLXSystem` no tiene contador: vive hasta `ADLXTerminate`.
    fn service(&self, i: usize) -> Result<Object, Code> {
        let mut p = null_mut();
        // SAFETY: posiciones con firma `f(this, T**)`.
        let r = unsafe { method::<Out<*mut c_void>>(self.system, i)(self.system, &mut p) };
        Object::from(r, p)
    }
}

/// `f(this, gpu, T**)` sobre el servicio de rendimiento.
fn for_gpu(performance: &Object, i: usize, gpu: &Object) -> Result<Object, Code> {
    let mut p = null_mut();
    // SAFETY: las dos posiciones usadas tienen esta firma.
    let r = unsafe { method::<Out2<*mut c_void>>(performance.0, i)(performance.0, gpu.0, &mut p) };
    Object::from(r, p)
}

#[derive(Default)]
pub struct Adlx {
    run: Option<Run>,
}

/// GPU de un fabricante según Windows. Evita cargar bibliotecas en equipos que no las necesitan.
pub fn has_gpu_from(brand: &str) -> bool {
    let Some(k) = Kmt::load() else { return false };
    let all = k.adapters();
    all.iter().for_each(|a| k.close(a));
    all.iter().any(|a| vendor(&a.name).as_deref() == Some(brand))
}

impl Provider for Adlx {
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
        if !has_gpu_from("AMD") {
            Compatibility::NotCompatible("no hay ninguna GPU AMD".into())
        } else if Library::system("amdadlx64.dll").is_none() {
            Compatibility::NotCompatible("el driver de AMD no incluye ADLX".into())
        } else {
            Compatibility::Compatible
        }
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let fatal = |w: &'static str| move |c: Code| ProviderError::Fatal(format!("{w} (código {})", c.0));
        let session = Session::get().map_err(ProviderError::Fatal)?;
        let list = session.service(slot::SYSTEM_GPUS).map_err(fatal("sin lista de GPU"))?;
        let performance = session.service(slot::SYSTEM_PERFORMANCE).map_err(fatal("sin servicio de rendimiento"))?;
        // SAFETY: `Size` no tiene argumentos y devuelve un entero.
        let count = unsafe { method::<unsafe extern "system" fn(*mut c_void) -> u32>(list.0, slot::LIST_SIZE)(list.0) };
        let (mut out, mut gpus) = (Discovery::default(), vec![]);
        for i in 0..count {
            type At = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
            let mut p = null_mut();
            // SAFETY: índice dentro del tamaño y destino válido.
            let r = unsafe { method::<At>(list.0, slot::LIST_AT_GPU)(list.0, i, &mut p) };
            let gpu = Object::from(r, p).map_err(fatal("GPU ilegible"))?;
            // SAFETY: posiciones con las firmas indicadas en ISystem.h.
            let (name, pnp, vram) = unsafe {
                (gpu.text(slot::GPU_NAME), gpu.text(slot::GPU_PNP), gpu.get(slot::GPU_VRAM_MB, 0u32).unwrap_or(0))
            };
            // Sin dirección PCI no se puede saber qué GPU es: mejor omitirla que duplicarla.
            let Some(id) = pnp.as_deref().and_then(pci_id) else { continue };
            let base = for_gpu(&performance, slot::PERFORMANCE_SUPPORTED, &gpu).map_err(fatal("sin métricas"))?;
            let newer = base.cast("IADLXGPUMetricsSupport1");
            // SAFETY: `Type(this, enum*)`.
            let integrated = unsafe { gpu.get(slot::GPU_TYPE, 0i32) } == Ok(INTEGRATED);
            let supported = |x: &Metric| {
                if integrated && SHARED_WITH_CPU.contains(&x.value) {
                    return false;
                }
                let o = if x.value == MEMORY_TEMPERATURE { newer.as_ref() } else { Some(&base) };
                // SAFETY: `IsSupported…(this, bool*)`; se lee como byte.
                o.is_some_and(|o| unsafe { o.get(x.support, 0u8) }.is_ok_and(|v| v != 0))
            };
            let d = Describe { device: &id, category: Category::Gpu, group: GROUP };
            let whole_board = METRICS.iter().any(|x| x.value == BOARD_POWER && supported(x));
            let mut sensors = vec![];
            for x in &METRICS {
                let mut s = d.number(x.metric, x.name, x.unit);
                let ok = supported(x);
                if x.value == BOARD_POWER {
                    s.name = power_name(whole_board).into();
                    // Sin el dato de la tarjeta, el consumo mostrado es el del chip y así se indica.
                    if !whole_board {
                        let chip = METRICS.iter().find(|y| y.value == CHIP_POWER).filter(|y| supported(y));
                        match chip {
                            Some(y) => sensors.push((y, out.sensor(s))),
                            None => out.unsupported(s),
                        }
                        continue;
                    }
                }
                if ok {
                    sensors.push((x, out.sensor(s)));
                } else {
                    out.unsupported(s);
                }
            }
            out.devices.push(DeviceInfo {
                id,
                category: Category::Gpu,
                name: name.unwrap_or_default(),
                vendor: Some("AMD".into()),
                properties: vec![],
                rank: vram as u64 * MIB as u64,
            });
            let extended = sensors.iter().any(|s| s.0.value == MEMORY_TEMPERATURE);
            gpus.push(Gpu { object: gpu, sensors, extended });
        }
        drop(list);
        self.run = Some(Run { gpus, performance, session, failed: false });
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let r = self.run.as_mut().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        for g in &r.gpus {
            let now = match for_gpu(&r.performance, slot::PERFORMANCE_CURRENT, &g.object) {
                Ok(o) => o,
                // GPU híbrida apagada: no hay nada que medir y no conviene despertarla.
                Err(GPU_INACTIVE) => {
                    g.sensors.iter().for_each(|(_, s)| out.push(*s, Reading::SensorUnavailable));
                    continue;
                }
                Err(c) => {
                    r.failed = true;
                    return Err(ProviderError::Transient(format!("ADLX: código {}", c.0)));
                }
            };
            let newer = g.extended.then(|| now.cast("IADLXGPUMetrics1")).flatten();
            for (x, s) in &g.sensors {
                let o = if x.value == MEMORY_TEMPERATURE { newer.as_ref() } else { Some(&now) };
                let v = o.ok_or(Code(-1)).and_then(|o| match x.kind {
                    // SAFETY: posición con firma `f(this, double*)`.
                    Kind::Real => unsafe { o.get(x.value, 0f64) },
                    // SAFETY: posición con firma `f(this, int*)`.
                    Kind::Scaled(k) => unsafe { o.get(x.value, 0i32) }.map(|v| v as f64 * k),
                });
                out.push(*s, v.map_or(Reading::SensorUnavailable, Reading::number));
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(Run { gpus, performance, session, failed }) = self.run.take() {
            // Los objetos se liberan siempre antes que su sesión.
            drop((gpus, performance));
            if !failed {
                session.keep();
            }
        }
    }
}
