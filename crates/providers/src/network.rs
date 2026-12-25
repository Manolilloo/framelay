//! Adaptadores de red. No registra direcciones IP ni MAC.

use crate::util::{Describe, from_wide};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    NetworkManagement::IpHelper::{
        FreeMibTable, GetBestInterface, GetBestInterfaceEx, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
    },
    Networking::WinSock::{AF_INET6, SOCKADDR_IN6},
};

pub const ID: &str = "windows-network";
const GROUP: PollGroup = PollGroup("network");

#[derive(Default)]
pub struct Network {
    adapters: HashMap<u64, Adapter>,
    at: Option<Instant>,
}

struct Adapter {
    down: SensorIdx,
    up: SensorIdx,
    total_down: SensorIdx,
    total_up: SensorIdx,
    active: SensorIdx,
    last: (u64, u64),
}

struct Row {
    luid: u64,
    index: u32,
    alias: String,
    description: String,
    hardware: bool,
    kind: u32,
    rx: u64,
    tx: u64,
}

fn rows() -> Result<Vec<Row>, ProviderError> {
    let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: `t` recibe una tabla que se libera al final.
    let r = unsafe { GetIfTable2(&mut t) };
    if r != 0 {
        return Err(ProviderError::Transient(format!("GetIfTable2 {r}")));
    }
    // SAFETY: `NumEntries` filas contiguas a partir de `Table`.
    let all: &[MIB_IF_ROW2] =
        unsafe { std::slice::from_raw_parts(std::ptr::addr_of!((*t).Table).cast(), (*t).NumEntries as usize) };
    let v = all.iter().filter_map(Row::from_raw).collect();
    // SAFETY: tabla devuelta por GetIfTable2.
    unsafe { FreeMibTable(t.cast()) };
    Ok(v)
}

impl Row {
    fn from_raw(r: &MIB_IF_ROW2) -> Option<Self> {
        let flags = r.InterfaceAndOperStatusFlags._bitfield;
        let (hardware, filter) = (flags & 1 != 0, flags & 2 != 0);
        // Fuera filtros, bucle local y túneles. De las virtuales, solo las que están en marcha.
        if filter || matches!(r.Type, 24 | 131) || (!hardware && (r.OperStatus != 1 || r.InOctets + r.OutOctets == 0)) {
            return None;
        }
        Some(Self {
            // SAFETY: unión de 64 bits, siempre legible como entero.
            luid: unsafe { r.InterfaceLuid.Value },
            index: r.InterfaceIndex,
            alias: from_wide(&r.Alias),
            description: from_wide(&r.Description),
            hardware,
            kind: r.Type,
            rx: r.InOctets,
            tx: r.OutOctets,
        })
    }
}

/// Interfaz que usaría Windows para salir a Internet. Consulta la tabla de rutas; no envía tráfico.
fn best_interface() -> Option<u32> {
    let mut i = 0;
    // SAFETY: destino válido.
    if unsafe { GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut i) } == 0 {
        return Some(i);
    }
    // Hay conexiones solo con IPv6. 2606:4700:4700::1111 es la misma dirección pública en IPv6.
    let mut to = SOCKADDR_IN6 { sin6_family: AF_INET6, ..Default::default() };
    to.sin6_addr.u.Byte = [0x26, 0x06, 0x47, 0, 0x47, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x11, 0x11];
    // SAFETY: dirección IPv6 completa y destino válido.
    (unsafe { GetBestInterfaceEx((&raw const to).cast(), &mut i) } == 0).then_some(i)
}

impl Provider for Network {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 50,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(GROUP, 1000, 250)],
            call_timeout: Duration::from_secs(5),
        }
    }

    fn probe(&mut self) -> Compatibility {
        Compatibility::Compatible
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let mut out = Discovery::default();
        self.adapters.clear();
        for r in rows()? {
            let id = DeviceId::new(format!("net:{:x}", r.luid));
            let d = Describe { device: &id, category: Category::Network, group: GROUP };
            let a = Adapter {
                down: out.sensor(d.number("Network.Download", "Descarga", Unit::BytePerSecond)),
                up: out.sensor(d.number("Network.Upload", "Subida", Unit::BytePerSecond)),
                total_down: out.sensor(d.number("Network.Total.Received", "Total recibido", Unit::Byte)),
                total_up: out.sensor(d.number("Network.Total.Sent", "Total enviado", Unit::Byte)),
                active: out.sensor(d.typed("Network.Active", "Salida a Internet", Unit::None, ValueType::Flag)),
                last: (r.rx, r.tx),
            };
            let kind = match r.kind {
                6 => "Ethernet",
                71 => "Wi-Fi",
                243 | 244 => "Red móvil",
                _ => "Otra",
            };
            out.devices.push(DeviceInfo {
                id,
                category: Category::Network,
                name: r.alias,
                vendor: None,
                properties: vec![
                    ("Adaptador".into(), r.description),
                    ("Tipo".into(), kind.into()),
                    ("Conexión".into(), if r.hardware { "física" } else { "virtual" }.into()),
                ],
                rank: 0,
            });
            self.adapters.insert(r.luid, a);
        }
        self.at = Some(Instant::now());
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let dt = self.at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        if dt < 0.1 {
            return Ok(());
        }
        let rows = rows()?;
        let known = rows.iter().filter(|r| self.adapters.contains_key(&r.luid)).count();
        if known != rows.len() || known != self.adapters.len() {
            return Err(ProviderError::TopologyChanged);
        }
        let best = best_interface();
        for r in rows {
            let Some(a) = self.adapters.get_mut(&r.luid) else { continue };
            // Si el contador retrocede (adaptador reiniciado) no hay ritmo que calcular.
            for (s, new, old) in [(a.down, r.rx, a.last.0), (a.up, r.tx, a.last.1)] {
                out.push(
                    s,
                    new.checked_sub(old).map_or(Reading::SensorUnavailable, |d| Reading::number(d as f64 / dt)),
                );
            }
            a.last = (r.rx, r.tx);
            out.number(a.total_down, r.rx as f64);
            out.number(a.total_up, r.tx as f64);
            out.push(a.active, best.map_or(Reading::SensorUnavailable, |b| Reading::flag(b == r.index)));
        }
        self.at = Some(Instant::now());
        Ok(())
    }

    fn stop(&mut self) {}
}
