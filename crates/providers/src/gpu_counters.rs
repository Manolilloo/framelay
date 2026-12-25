//! Uso de GPU por motor y memoria dedicada, según los contadores de Windows.

use crate::{
    d3dkmt::{Kmt, vendor},
    pdh::*,
    util::Describe,
};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub const ID: &str = "windows-gpu-counters";
const GROUP: PollGroup = PollGroup("gpu-counters");

const TYPES: [(&str, &str, &str); 5] = [
    ("3D", "GPU.Usage.3D", "Motor 3D"),
    ("Compute", "GPU.Usage.Compute", "Motor de cálculo"),
    ("Copy", "GPU.Usage.Copy", "Motor de copia"),
    ("VideoEncode", "GPU.Usage.Encoder", "Codificación de vídeo"),
    ("VideoDecode", "GPU.Usage.Decoder", "Decodificación de vídeo"),
];

#[derive(Default)]
pub struct GpuCounters {
    run: Option<Run>,
}

struct Run {
    query: Query,
    engines: Counter,
    memory: Option<Counter>,
    gpus: HashMap<[u32; 2], Gpu>,
    load: HashMap<([u32; 2], u32), (Option<usize>, f64)>,
    last: Instant,
}

struct Gpu {
    total: SensorIdx,
    types: [SensorIdx; 5],
    used: Option<SensorIdx>,
}

/// `pid_1_luid_0x00000000_0x00011ABD_phys_0_eng_3_engtype_VideoEncode` → (LUID, motor, tipo)
fn parse_engine(n: &str) -> Option<([u32; 2], u32, Option<usize>)> {
    let luid = parse_luid(n)?;
    let (_, rest) = n.split_once("_eng_")?;
    let (eng, kind) = rest.split_once("_engtype_")?;
    let kind = kind.replace(' ', "");
    // `Compute_0`, `Compute_1`... son el mismo tipo.
    let t = TYPES.iter().position(|t| kind == t.0 || kind.strip_prefix(t.0).is_some_and(|r| r.starts_with('_')));
    Some((luid, eng.parse().ok()?, t))
}

fn parse_luid(n: &str) -> Option<[u32; 2]> {
    let (_, r) = n.split_once("luid_0x")?;
    let (high, r) = r.split_once("_0x")?;
    let low = r.split('_').next()?;
    Some([u32::from_str_radix(low, 16).ok()?, u32::from_str_radix(high, 16).ok()?])
}

impl Provider for GpuCounters {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 30,
            needs_admin: false,
            optional: None,
            // Cientos de instancias, una por proceso y motor: no merece la pena ir más rápido.
            groups: vec![GroupSpec::new(GROUP, 1000, 1000)],
            call_timeout: Duration::from_secs(10),
        }
    }

    fn probe(&mut self) -> Compatibility {
        Compatibility::Compatible
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let kmt = Kmt::load().ok_or_else(|| ProviderError::Fatal("D3DKMT no disponible".into()))?;
        let mut q = Query::open()?;
        let engines = q
            .add(r"\GPU Engine(*)\Utilization Percentage")
            .ok_or_else(|| ProviderError::Fatal("faltan los contadores de GPU".into()))?;
        let memory = q.add(r"\GPU Adapter Memory(*)\Dedicated Usage");
        q.collect()?;
        let mut out = Discovery::default();
        let mut gpus = HashMap::new();
        for a in kmt.adapters() {
            let d = Describe { device: &a.id, category: Category::Gpu, group: GROUP };
            let g = Gpu {
                total: out.sensor(d.number("GPU.Usage.Total", "Uso", Unit::Percent)),
                types: TYPES.map(|(_, m, n)| out.sensor(d.number(m, n, Unit::Percent))),
                used: memory.map(|_| out.sensor(d.number("GPU.Memory.Used", "VRAM utilizada", Unit::Byte))),
            };
            out.devices.push(DeviceInfo {
                id: a.id.clone(),
                category: Category::Gpu,
                name: a.name.clone(),
                vendor: vendor(&a.name),
                properties: vec![],
                rank: 0,
            });
            gpus.insert(a.luid, g);
            kmt.close(&a);
        }
        self.run = Some(Run { query: q, engines, memory, gpus, load: HashMap::new(), last: Instant::now() });
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let r = self.run.as_mut().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        if r.last.elapsed() < Duration::from_millis(300) {
            return Ok(());
        }
        r.query.collect()?;
        r.last = Instant::now();
        // Suma por motor entre procesos; el uso total es el del motor más cargado.
        r.load.clear();
        let load = &mut r.load;
        r.query.each(r.engines, |n, v| {
            if let Some((luid, eng, t)) = parse_engine(n) {
                load.entry((luid, eng)).or_insert((t, 0.0)).1 += v;
            }
        });
        for (luid, g) in &r.gpus {
            let mine = || load.iter().filter(|((l, _), _)| l == luid).map(|(_, v)| *v);
            let top = |it: &mut dyn Iterator<Item = f64>| {
                // Sin instancias no sabemos si el motor existe: no se inventa un cero.
                it.reduce(f64::max).map_or(Reading::SensorUnavailable, |v| Reading::number(v.clamp(0.0, 100.0)))
            };
            out.push(g.total, top(&mut mine().map(|v| v.1)));
            for (i, s) in g.types.iter().enumerate() {
                out.push(*s, top(&mut mine().filter(|v| v.0 == Some(i)).map(|v| v.1)));
            }
        }
        if let Some(m) = r.memory {
            let gpus = &r.gpus;
            r.query.each(m, |n, v| {
                if let Some(s) = parse_luid(n).and_then(|l| gpus.get(&l)).and_then(|g| g.used) {
                    out.number(s, v);
                }
            });
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.run = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_names() {
        let p = |t: &str| parse_engine(&format!("pid_9_luid_0x00000001_0x00011ABD_phys_0_eng_6_engtype_{t}"));
        assert_eq!(p("VideoEncode"), Some(([0x11ABD, 1], 6, Some(3))));
        assert_eq!(p("Compute_1").unwrap().2, Some(1));
        assert_eq!(p("High Priority 3D").unwrap().2, None);
        assert_eq!(p("Copy").unwrap().2, Some(2));
        assert_eq!(parse_luid("luid_0x00000000_0x00014D8B_phys_0"), Some([0x14D8B, 0]));
        for bad in ["", "luid_0x", "pid_1_luid_0xZZ_0x1_phys_0", "luid_0x0_0x1_eng_x_engtype_3D"] {
            assert_eq!(parse_engine(bad), None);
        }
    }
}
