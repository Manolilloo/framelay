//! Discos: actividad, espacio, temperatura y salud NVMe. Abre los discos sin permiso de
//! lectura ni escritura, solo para consultar sus propiedades.

use crate::util::{Describe, Handle, wide};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::time::Duration;
use windows_sys::Win32::{
    Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
        OPEN_EXISTING,
    },
    System::IO::DeviceIoControl,
};

pub const ID: &str = "windows-storage";
const ACTIVITY: PollGroup = PollGroup("disk-activity");
const HEALTH: PollGroup = PollGroup("disk-health");

const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
const IOCTL_STORAGE_GET_DEVICE_NUMBER: u32 = 0x002D_1080;
const IOCTL_DISK_GET_DRIVE_GEOMETRY_EX: u32 = 0x0007_00A0;
const IOCTL_DISK_PERFORMANCE: u32 = 0x0007_0020;
const IOCTL_DISK_GET_DRIVE_LAYOUT_EX: u32 = 0x0007_0050;
const DRIVE_FIXED: u32 = 3;
const MAX_DISKS: u32 = 64;

#[derive(Default)]
pub struct Storage {
    disks: Vec<Disk>,
}

struct Disk {
    number: u32,
    handle: Handle,
    volumes: Vec<u8>,
    last: Option<Perf>,
    /// `None`: Windows no lleva la cuenta de su actividad.
    activity: Option<[SensorIdx; 4]>,
    space: Option<[SensorIdx; 2]>,
    temperature: Option<SensorIdx>,
    health: Option<[SensorIdx; 3]>,
}

fn open(path: &str) -> Option<Handle> {
    let p = wide(path);
    // SAFETY: cadena terminada en nulo; acceso 0 = solo consultas de propiedades.
    Handle::valid(unsafe {
        CreateFileW(
            p.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    })
}

fn ioctl(h: &Handle, code: u32, input: &[u8], out_len: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u64; out_len.div_ceil(8)];
    let mut got = 0u32;
    let ip = if input.is_empty() { std::ptr::null() } else { input.as_ptr().cast() };
    // SAFETY: tamaños reales de ambos buffers; operación síncrona.
    let ok = unsafe {
        DeviceIoControl(
            h.0,
            code,
            ip,
            input.len() as u32,
            out.as_mut_ptr().cast(),
            out_len as u32,
            &mut got,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then(|| out.iter().flat_map(|w| w.to_ne_bytes()).take(got as usize).collect())
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn i64_at(b: &[u8], o: usize) -> Option<i64> {
    Some(i64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

fn property(h: &Handle, id: u32, len: usize) -> Option<Vec<u8>> {
    let mut q = [0u8; 12];
    q[..4].copy_from_slice(&id.to_le_bytes());
    ioctl(h, IOCTL_STORAGE_QUERY_PROPERTY, &q, len)
}

#[derive(Debug, PartialEq, Clone, Copy)]
struct Health {
    warning: u8,
    celsius: Option<f64>,
    spare_percent: u8,
    used_percent: u8,
}

/// Página SMART / Health (02h) de NVMe.
fn parse_health(log: &[u8]) -> Option<Health> {
    let kelvin = u16::from_le_bytes([*log.get(1)?, *log.get(2)?]);
    Some(Health {
        warning: log[0],
        celsius: (kelvin > 0).then_some(kelvin as f64 - 273.0),
        spare_percent: *log.get(3)?,
        used_percent: *log.get(5)?,
    })
}

fn nvme_health(h: &Handle) -> Option<Health> {
    const DATA: usize = 48; // consulta (8) + STORAGE_PROTOCOL_SPECIFIC_DATA (40)
    let mut q = vec![0u8; DATA + 512];
    // StorageDeviceProtocolSpecificProperty, NVMe, página de registro 02h.
    for (i, v) in [50u32, 0, 3, 2, 2, 0, 40, 512].into_iter().enumerate() {
        q[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    let len = q.len();
    let r = ioctl(h, IOCTL_STORAGE_QUERY_PROPERTY, &q, len)?;
    let start = 8 + u32_at(&r, 8 + 16)? as usize;
    parse_health(r.get(start..start + 512)?)
}

fn temperature_property(h: &Handle) -> Option<f64> {
    let r = property(h, 52, 512)?;
    let count = u16::from_le_bytes([*r.get(12)?, *r.get(13)?]);
    let t = i16::from_le_bytes([*r.get(26)?, *r.get(27)?]);
    (count > 0 && t != i16::MIN).then_some(t as f64)
}

/// DISK_PERFORMANCE; tiempos en unidades de 100 ns.
#[derive(Debug, Clone, Copy)]
struct Perf {
    read: i64,
    written: i64,
    busy_ops: i64,
    idle: i64,
    ops: u32,
    at: i64,
}

fn parse_perf(b: &[u8]) -> Option<Perf> {
    Some(Perf {
        read: i64_at(b, 0)?,
        written: i64_at(b, 8)?,
        busy_ops: i64_at(b, 16)? + i64_at(b, 24)?,
        idle: i64_at(b, 32)?,
        ops: u32_at(b, 40)?.wrapping_add(u32_at(b, 44)?),
        at: i64_at(b, 56)?,
    })
}

/// [lectura B/s, escritura B/s, actividad %, latencia ms]
fn rates(a: &Perf, b: &Perf) -> [Reading; 4] {
    let dt = (b.at - a.at) as f64;
    if dt <= 0.0 || b.read < a.read || b.written < a.written {
        return [const { Reading::SensorUnavailable }; 4];
    }
    let per_s = |d: i64| Reading::number(d as f64 / (dt / 1e7));
    let ops = b.ops.wrapping_sub(a.ops);
    [
        per_s(b.read - a.read),
        per_s(b.written - a.written),
        Reading::number((100.0 * (1.0 - (b.idle - a.idle) as f64 / dt)).clamp(0.0, 100.0)),
        // Sin operaciones no existe tiempo de respuesta: no es cero.
        if ops == 0 {
            Reading::SensorUnavailable
        } else {
            Reading::number((b.busy_ops - a.busy_ops) as f64 / 1e4 / ops as f64)
        },
    ]
}

/// Identidad del disco que no cambia al reiniciar ni al cambiarlo de puerto: un resumen del
/// identificador de su tabla de particiones. No es el número de serie ni permite obtenerlo.
fn layout_id(b: &[u8]) -> Option<u32> {
    let id = match u32_at(b, 0)? {
        0 => b.get(8..12)?, // MBR: firma
        1 => b.get(8..24)?, // GPT: GUID del disco
        _ => return None,
    };
    let hash = id.iter().fold(0x811c_9dc5u32, |h, x| (h ^ *x as u32).wrapping_mul(0x0100_0193));
    id.iter().any(|x| *x != 0).then_some(hash)
}

/// Letras de unidades fijas y su disco físico.
fn volumes() -> Vec<(u8, u32)> {
    // SAFETY: sin parámetros.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let l = (b'A' + i) as char;
            // SAFETY: ruta terminada en nulo.
            if unsafe { GetDriveTypeW(wide(&format!("{l}:\\")).as_ptr()) } != DRIVE_FIXED {
                return None;
            }
            let r = ioctl(&open(&format!(r"\\.\{l}:"))?, IOCTL_STORAGE_GET_DEVICE_NUMBER, &[], 12)?;
            Some((b'A' + i, u32_at(&r, 4)?))
        })
        .collect()
}

fn free_space(letter: u8) -> Option<(u64, u64)> {
    let (mut total, mut free) = (0u64, 0u64);
    let p = wide(&format!("{}:\\", letter as char));
    // SAFETY: destinos válidos.
    (unsafe { GetDiskFreeSpaceExW(p.as_ptr(), std::ptr::null_mut(), &mut total, &mut free) } != 0)
        .then_some((total, free))
}

fn present() -> Vec<u32> {
    (0..MAX_DISKS).filter(|n| open(&format!(r"\\.\PhysicalDrive{n}")).is_some()).collect()
}

impl Provider for Storage {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 50,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(ACTIVITY, 1000, 250), GroupSpec::new(HEALTH, 30_000, 5000)],
            // Un disco mecánico dormido puede tardar varios segundos en responder.
            call_timeout: Duration::from_secs(20),
        }
    }

    fn probe(&mut self) -> Compatibility {
        if present().is_empty() {
            Compatibility::NotCompatible("no se puede consultar ningún disco".into())
        } else {
            Compatibility::Compatible
        }
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let mut out = Discovery::default();
        let vols = volumes();
        let system = std::env::var("SystemDrive").ok().and_then(|d| d.bytes().next());
        let mut used = std::collections::HashSet::new();
        self.disks.clear();
        for number in present() {
            let Some(handle) = open(&format!(r"\\.\PhysicalDrive{number}")) else { continue };
            let desc = property(&handle, 0, 1024).unwrap_or_default();
            let text = |o: usize| {
                let at = u32_at(&desc, o).filter(|v| *v != 0)? as usize;
                let s = desc.get(at..)?.split(|b| *b == 0).next()?;
                Some(String::from_utf8_lossy(s).trim().to_owned()).filter(|s| !s.is_empty())
            };
            let bus = match u32_at(&desc, 28) {
                Some(17) => "NVMe",
                Some(11) => "SATA",
                Some(7) => "USB",
                Some(8) => "RAID",
                Some(3) => "ATA",
                Some(10) => "SAS",
                Some(12 | 13) => "tarjeta de memoria",
                Some(16) => "espacios de almacenamiento",
                Some(19) => "UFS",
                Some(14 | 15) => "virtual",
                _ => "otro",
            };
            let kind = match property(&handle, 7, 12).and_then(|b| b.get(8).copied()) {
                Some(0) => "SSD",
                Some(_) => "HDD",
                None => "desconocido",
            };
            let size = ioctl(&handle, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], 256).and_then(|b| i64_at(&b, 24));
            let stable = ioctl(&handle, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, &[], 32 << 10).and_then(|b| layout_id(&b));
            // Sin tabla de particiones, o con discos clonados, solo queda el número de Windows.
            let id = stable.filter(|i| used.insert(*i)).map_or(format!("disk:{number}"), |i| format!("disk:{i:08x}"));
            let id = DeviceId::new(id);
            let act = Describe { device: &id, category: Category::Storage, group: ACTIVITY };
            let hea = Describe { group: HEALTH, ..act };
            let letters: Vec<u8> = vols.iter().filter(|v| v.1 == number).map(|v| v.0).collect();
            let nvme = nvme_health(&handle);
            let mut one = |ok: bool, d: SensorDescriptor| {
                if ok {
                    Some(out.sensor(d))
                } else {
                    out.unsupported(d);
                    None
                }
            };
            let temperature = one(
                nvme.is_some_and(|h| h.celsius.is_some()) || temperature_property(&handle).is_some(),
                hea.number("Storage.Temperature", "Temperatura", Unit::Celsius),
            );
            let w = one(nvme.is_some(), hea.number("Storage.Health.Wear", "Desgaste", Unit::Percent));
            let s = one(nvme.is_some(), hea.number("Storage.Health.Spare", "Reserva disponible", Unit::Percent));
            let c =
                one(nvme.is_some(), hea.typed("Storage.Health.Warning", "Aviso crítico", Unit::None, ValueType::Flag));
            let space = (!letters.is_empty()).then(|| {
                [
                    out.sensor(hea.number("Storage.Space.Used", "Espacio utilizado", Unit::Byte)),
                    out.sensor(hea.number("Storage.Space.Free", "Espacio disponible", Unit::Byte)),
                ]
            });
            let last = ioctl(&handle, IOCTL_DISK_PERFORMANCE, &[], 88).and_then(|b| parse_perf(&b));
            let activity = [
                act.number("Storage.Read", "Lectura", Unit::BytePerSecond),
                act.number("Storage.Write", "Escritura", Unit::BytePerSecond),
                act.number("Storage.Activity", "Actividad", Unit::Percent),
                act.number("Storage.ResponseTime", "Tiempo de respuesta", Unit::Millisecond),
            ];
            let activity = if last.is_some() {
                Some(activity.map(|d| out.sensor(d)))
            } else {
                activity.into_iter().for_each(|d| out.unsupported(d));
                None
            };
            out.devices.push(DeviceInfo {
                id,
                category: Category::Storage,
                name: text(16).unwrap_or_else(|| format!("Disco {number}")),
                vendor: text(12),
                properties: vec![
                    ("Tipo".into(), kind.into()),
                    ("Bus".into(), bus.into()),
                    ("Capacidad".into(), size.map_or("desconocida".into(), |s| format!("{:.0} GB", s as f64 / 1e9))),
                    (
                        "Unidades".into(),
                        letters.iter().map(|l| format!("{}: ", *l as char)).collect::<String>().trim().into(),
                    ),
                ],
                rank: letters.iter().any(|l| Some(*l) == system) as u64,
            });
            let health = w.zip(s).zip(c).map(|((w, s), c)| [w, s, c]);
            self.disks.push(Disk { number, handle, volumes: letters, last, activity, space, temperature, health });
        }
        Ok(out)
    }

    fn poll(&mut self, group: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        if group == HEALTH {
            if !self.disks.iter().map(|d| d.number).eq(present()) {
                return Err(ProviderError::TopologyChanged);
            }
            for d in &self.disks {
                let h = d.health.and_then(|_| nvme_health(&d.handle));
                if let Some(s) = d.temperature {
                    let t = h.and_then(|h| h.celsius).or_else(|| temperature_property(&d.handle));
                    out.push(s, t.map_or(Reading::TemporaryFailure, Reading::number));
                }
                if let Some([wear, spare, warn]) = d.health {
                    let f = |v: fn(&Health) -> Reading| h.as_ref().map_or(Reading::TemporaryFailure, v);
                    out.push(wear, f(|h| Reading::number(h.used_percent as f64)));
                    out.push(spare, f(|h| Reading::number(h.spare_percent as f64)));
                    out.push(warn, f(|h| Reading::flag(h.warning != 0)));
                }
                if let Some([used, free]) = d.space {
                    // Todas las unidades o ninguna: una suma parcial sería engañosa.
                    let sum = d
                        .volumes
                        .iter()
                        .map(|l| free_space(*l))
                        .try_fold((0, 0), |a, v| v.map(|v| (a.0 + v.0, a.1 + v.1)));
                    out.push(used, sum.map_or(Reading::SensorUnavailable, |(t, f)| Reading::number((t - f) as f64)));
                    out.push(free, sum.map_or(Reading::SensorUnavailable, |(_, f)| Reading::number(f as f64)));
                }
            }
            return Ok(());
        }
        for d in &mut self.disks {
            let Some(activity) = d.activity else { continue };
            let Some(now) = ioctl(&d.handle, IOCTL_DISK_PERFORMANCE, &[], 88).and_then(|b| parse_perf(&b)) else {
                activity.iter().for_each(|s| out.push(*s, Reading::TemporaryFailure));
                continue;
            };
            match &d.last {
                Some(p) if now.at - p.at < 1_000_000 => continue, // menos de 100 ms
                Some(p) => activity.iter().zip(rates(p, &now)).for_each(|(s, r)| out.push(*s, r)),
                None => {}
            }
            d.last = Some(now);
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.disks.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_identity_needs_a_partition_table() {
        let mut gpt = vec![0u8; 48];
        gpt[0] = 1;
        assert_eq!(layout_id(&gpt), None, "un identificador vacío no distingue discos");
        gpt[8..24].copy_from_slice(&[7; 16]);
        let a = layout_id(&gpt).unwrap();
        gpt[4] = 9; // el número de particiones no forma parte de la identidad
        assert_eq!(layout_id(&gpt), Some(a));
        gpt[23] = 8;
        assert_ne!(layout_id(&gpt), Some(a));
        gpt[0] = 2; // sin inicializar
        assert_eq!(layout_id(&gpt), None);
        assert_eq!(layout_id(&[1, 0]), None);
    }

    #[test]
    fn disks_without_activity_counters() {
        let disk = |activity| Disk {
            number: 0,
            handle: open("NUL").unwrap(), // no es un disco: no contesta a nada
            volumes: vec![],
            last: None,
            activity,
            space: None,
            temperature: None,
            health: None,
        };
        let read = |activity| {
            let (mut p, mut out) = (Storage { disks: vec![disk(activity)] }, SampleSink::default());
            p.poll(ACTIVITY, &mut out).unwrap();
            out.drain().map(|(_, r)| r).collect::<Vec<_>>()
        };
        assert_eq!(read(None), [], "si nunca los tuvo, no es un fallo");
        assert_eq!(read(Some([0, 1, 2, 3].map(SensorIdx))), [const { Reading::TemporaryFailure }; 4]);
    }

    #[test]
    fn health_page() {
        let mut p = [0u8; 512];
        p[1..3].copy_from_slice(&314u16.to_le_bytes());
        (p[3], p[5]) = (100, 8);
        assert_eq!(
            parse_health(&p),
            Some(Health { warning: 0, celsius: Some(41.0), spare_percent: 100, used_percent: 8 })
        );
        assert_eq!(parse_health(&[0; 512]).unwrap().celsius, None, "0 K significa que no hay dato");
        assert_eq!(parse_health(&[0; 2]), None);
    }

    #[test]
    fn disk_rates() {
        let a = Perf { read: 0, written: 0, busy_ops: 0, idle: 0, ops: u32::MAX, at: 0 };
        let b = Perf { read: 2_000_000, written: 500_000, busy_ops: 100_000, idle: 15_000_000, ops: 9, at: 20_000_000 };
        let r = rates(&a, &b).map(|r| r.as_number().unwrap());
        assert_eq!(r, [1_000_000.0, 250_000.0, 25.0, 1.0]);
        let idle = Perf { ops: 9, idle: 35_000_000, at: 40_000_000, ..b };
        assert_eq!(rates(&b, &idle)[3], Reading::SensorUnavailable);
        assert_eq!(rates(&b, &a)[0], Reading::SensorUnavailable);
    }
}
