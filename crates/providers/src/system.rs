//! Memoria RAM y placa base.

use crate::{smbios, util::Describe};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::time::Duration;
use windows_sys::Win32::System::{
    ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION},
    SystemInformation::{GetSystemFirmwareTable, GlobalMemoryStatusEx, MEMORYSTATUSEX},
};

pub const ID: &str = "windows-system";
const GROUP: PollGroup = PollGroup("memory");

#[derive(Default)]
pub struct System {
    s: Vec<SensorIdx>,
}

fn last_error(what: &str) -> ProviderError {
    ProviderError::Transient(format!("{what}: {}", std::io::Error::last_os_error()))
}

fn firmware() -> smbios::Tables {
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    // SAFETY: primera llamada para conocer el tamaño.
    let n = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    let mut b = vec![0u8; n as usize];
    // SAFETY: buffer de `n` bytes.
    let got = unsafe { GetSystemFirmwareTable(RSMB, 0, b.as_mut_ptr(), n) };
    b.truncate(got.min(n) as usize);
    smbios::parse(&b)
}

impl Provider for System {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 50,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(GROUP, 1000, 100)],
            call_timeout: Duration::from_secs(5),
        }
    }

    fn probe(&mut self) -> Compatibility {
        Compatibility::Compatible
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let mut out = Discovery::default();
        let t = firmware();
        let id = DeviceId::new("ram:0");
        let d = Describe { device: &id, category: Category::Memory, group: GROUP };
        self.s = [
            ("Memory.Usage", "Uso", Unit::Percent),
            ("Memory.Total", "Total", Unit::Byte),
            ("Memory.Used", "Utilizada", Unit::Byte),
            ("Memory.Available", "Disponible", Unit::Byte),
            ("Memory.Committed", "Comprometida", Unit::Byte),
            ("Memory.CommitLimit", "Límite de compromiso", Unit::Byte),
            ("Memory.Cached", "Caché del sistema", Unit::Byte),
        ]
        .map(|(m, n, u)| out.sensor(d.number(m, n, u)))
        .to_vec();
        let mut properties: Vec<_> = t
            .modules
            .iter()
            .map(|m| {
                let speed = m.speed_mts.map_or(String::new(), |v| format!(" a {v} MT/s"));
                let size = format!("{} GiB{speed}", m.bytes >> 30);
                let text: Vec<_> = [&size, &m.manufacturer, &m.part].into_iter().filter(|s| !s.is_empty()).collect();
                (format!("Módulo {}", m.slot).trim().into(), text.into_iter().cloned().collect::<Vec<_>>().join(" "))
            })
            .collect();
        properties.insert(0, ("Módulos".into(), t.modules.len().to_string()));
        out.devices.push(DeviceInfo {
            id,
            category: Category::Memory,
            name: "Memoria RAM".into(),
            vendor: None,
            properties,
            rank: 0,
        });
        if let Some((vendor, name)) = t.board {
            let id = DeviceId::new("board:0");
            out.devices.push(DeviceInfo {
                id,
                category: Category::Board,
                name: if name.is_empty() { "Placa base".into() } else { name },
                vendor: Some(vendor).filter(|v| !v.is_empty()),
                properties: vec![],
                rank: 0,
            });
        }
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: estructura con su tamaño declarado.
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return Err(last_error("GlobalMemoryStatusEx"));
        }
        let (total, free) = (m.ullTotalPhys as f64, m.ullAvailPhys as f64);
        for (i, v) in [(total - free) / total * 100.0, total, total - free, free].into_iter().enumerate() {
            out.number(self.s[i], v);
        }
        let mut p = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
        // SAFETY: estructura con su tamaño declarado.
        if unsafe { GetPerformanceInfo(&mut p, p.cb) } == 0 {
            return Err(last_error("GetPerformanceInfo"));
        }
        for (i, pages) in [p.CommitTotal, p.CommitLimit, p.SystemCache].into_iter().enumerate() {
            out.number(self.s[4 + i], pages as f64 * p.PageSize as f64);
        }
        Ok(())
    }

    fn stop(&mut self) {}
}
