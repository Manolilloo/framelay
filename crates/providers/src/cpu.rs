//! CPU mediante contadores de Windows. La temperatura necesita un driver y no se ofrece aquí.

use crate::{pdh::*, util::Describe};
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, RelationProcessorCore};

pub const ID: &str = "windows-cpu";
const GROUP: PollGroup = PollGroup("cpu");

#[derive(Default)]
pub struct Cpu {
    run: Option<Run>,
}

struct Run {
    query: Query,
    time: Counter,
    perf: Counter,
    utility: Option<Counter>,
    limit: Option<Counter>,
    energy: Option<Counter>,
    nominal: Nominal,
    s: Sensors,
    last: Instant,
}

/// Frecuencia nominal de cada hilo. En una CPU híbrida los núcleos eficientes tienen otra.
#[derive(Default)]
struct Nominal {
    threads: HashMap<String, f64>,
    mean: f64,
}

impl Nominal {
    /// `frequency` y `percent`: lo que Windows da de cada hilo. Con el procesador en un estado de
    /// ahorro, la primera puede venir ya reducida; la segunda dice cuánto.
    fn new(frequency: HashMap<String, f64>, percent: &HashMap<String, f64>) -> Self {
        let full = |n: &str, v: f64| match percent.get(n) {
            Some(p) if (1.0..100.0).contains(p) => v * 100.0 / p,
            _ => v,
        };
        let threads: HashMap<_, _> = frequency.into_iter().map(|(n, v)| (n.clone(), full(&n, v))).collect();
        let mean = threads.values().sum::<f64>() / threads.len().max(1) as f64;
        Self { threads, mean }
    }

    fn text(&self) -> String {
        let mut v: Vec<_> = self.threads.values().map(|v| v.round() as u32).collect();
        v.sort_by(|a, b| b.cmp(a));
        v.dedup();
        v.iter().map(|v| format!("{v} MHz")).collect::<Vec<_>>().join(" / ")
    }
}

struct Sensors {
    usage: SensorIdx,
    busiest: SensorIdx,
    clock: SensorIdx,
    effective: Option<SensorIdx>,
    limit: Option<(SensorIdx, SensorIdx)>,
    threads: HashMap<String, (SensorIdx, SensorIdx)>,
    power: HashMap<String, SensorIdx>,
}

/// `0,12` → (grupo, procesador). Los totales no son hilos.
fn thread_key(name: &str) -> Option<(u32, u32)> {
    let (g, i) = name.split_once(',')?;
    Some((g.parse().ok()?, i.parse().ok()?))
}

/// `RAPL_Package0_PKG` → paquete; `RAPL_Package0_Core3_CORE` → núcleo 3. Solo el primer zócalo.
fn power_metric(name: &str) -> Option<(String, String)> {
    let rest = name.strip_prefix("RAPL_Package0_")?;
    if rest == "PKG" {
        return Some(("CPU.Power.Package".into(), "Consumo del paquete".into()));
    }
    let n: u32 = rest.strip_prefix("Core")?.strip_suffix("_CORE")?.parse().ok()?;
    Some((format!("CPU.Power.Core.{n}"), format!("Consumo del núcleo {n}")))
}

impl Provider for Cpu {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 50,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(GROUP, 1000, 250)],
            call_timeout: Duration::from_secs(10),
        }
    }

    fn probe(&mut self) -> Compatibility {
        Compatibility::Compatible
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let mut q = Query::open()?;
        let mut need = |p: &str| q.add(p).ok_or_else(|| ProviderError::Fatal(format!("falta el contador {p}")));
        let time = need(r"\Processor Information(*)\% Processor Time")?;
        let perf = need(r"\Processor Information(*)\% Processor Performance")?;
        let freq = need(r"\Processor Information(*)\Processor Frequency")?;
        let percent = q.add(r"\Processor Information(*)\% of Maximum Frequency");
        let utility = q.add(r"\Processor Information(_Total)\% Processor Utility");
        let limit = q.add(r"\Processor Information(_Total)\% Performance Limit");
        let energy = q.add(r"\Energy Meter(*)\Power");
        // Los contadores de ritmo necesitan dos muestras.
        q.collect()?;
        std::thread::sleep(Duration::from_millis(120));
        q.collect()?;

        let id = DeviceId::new("cpu:0");
        let d = Describe { device: &id, category: Category::Cpu, group: GROUP };
        let mut out = Discovery::default();
        let (mut keys, mut frequency, mut reduced) = (vec![], HashMap::new(), HashMap::new());
        q.each(freq, |n, v| {
            if let Some(k) = thread_key(n) {
                keys.push((k, n.to_owned()));
                frequency.insert(n.to_owned(), v);
            }
        });
        if let Some(p) = percent {
            q.each(p, |n, v| _ = reduced.insert(n.to_owned(), v));
        }
        let nominal = Nominal::new(frequency, &reduced);
        keys.sort();
        let usage = out.sensor(d.number("CPU.Usage.Total", "Uso total", Unit::Percent));
        let busiest = out.sensor(d.number("CPU.Usage.Busiest", "Uso del hilo más cargado", Unit::Percent));
        let clock = out.sensor(d.number("CPU.Clock.Active", "Frecuencia media en actividad", Unit::Megahertz));
        let effective = utility.map(|_| {
            out.sensor(d.number("CPU.Clock.Effective", "Frecuencia efectiva (incluye reposo)", Unit::Megahertz))
        });
        let limit_s = limit.map(|_| {
            (
                out.sensor(d.number("CPU.Limit.Percent", "Rendimiento máximo permitido", Unit::Percent)),
                out.sensor(d.typed("CPU.Limit.Active", "Limitación activa", Unit::None, ValueType::Flag)),
            )
        });
        let threads: HashMap<_, _> = keys
            .iter()
            .enumerate()
            .map(|(i, (_, name))| {
                let u =
                    out.sensor(d.number(format!("CPU.Usage.Thread.{i}"), format!("Uso del hilo {i}"), Unit::Percent));
                let c = out.sensor(d.number(
                    format!("CPU.Clock.Thread.{i}"),
                    format!("Frecuencia del hilo {i}"),
                    Unit::Megahertz,
                ));
                (name.clone(), (u, c))
            })
            .collect();
        let mut meters = vec![];
        if let Some(e) = energy {
            q.each(e, |n, _| meters.extend(power_metric(n).map(|m| (n.to_owned(), m))));
        }
        meters.sort();
        let power: HashMap<_, _> =
            meters.into_iter().map(|(raw, (m, n))| (raw, out.sensor(d.number(m, n, Unit::Watt)))).collect();
        if !power.contains_key("RAPL_Package0_PKG") {
            out.unsupported(d.number("CPU.Power.Package", "Consumo del paquete", Unit::Watt));
        }
        out.unsupported(d.number("CPU.Temperature.Package", "Temperatura del paquete", Unit::Celsius));
        out.unsupported(d.number("CPU.Voltage", "Voltaje", Unit::Volt));

        let (name, vendor) = brand();
        out.devices.push(DeviceInfo {
            id,
            category: Category::Cpu,
            name,
            vendor,
            properties: vec![
                ("Núcleos físicos".into(), cores_text(&core_classes())),
                ("Hilos".into(), keys.len().to_string()),
                ("Frecuencia nominal".into(), nominal.text()),
            ],
            rank: 0,
        });
        let s = Sensors { usage, busiest, clock, effective, limit: limit_s, threads, power };
        self.run = Some(Run { query: q, time, perf, utility, limit, energy, nominal, s, last: Instant::now() });
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let r = self.run.as_mut().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        if r.last.elapsed() < Duration::from_millis(100) {
            return Ok(()); // intervalo demasiado corto para un ritmo fiable
        }
        r.query.collect()?;
        r.last = Instant::now();
        let (s, nominal) = (&r.s, &r.nominal);
        let mut most = None::<f64>;
        r.query.each(r.time, |n, v| {
            let v = v.clamp(0.0, 100.0);
            if n == "_Total" {
                out.number(s.usage, v);
            } else if let Some((u, _)) = s.threads.get(n) {
                out.number(*u, v);
                most = Some(most.map_or(v, |m| m.max(v)));
            }
        });
        if let Some(v) = most {
            out.number(s.busiest, v);
        }
        r.query.each(r.perf, |n, v| {
            if n == "_Total" {
                out.number(s.clock, v / 100.0 * nominal.mean);
            } else if let (Some((_, c)), Some(mhz)) = (s.threads.get(n), nominal.threads.get(n)) {
                out.number(*c, v / 100.0 * mhz);
            }
        });
        if let (Some(c), Some(i)) = (r.utility, s.effective) {
            r.query.each(c, |_, v| out.number(i, v / 100.0 * nominal.mean));
        }
        if let (Some(c), Some((p, f))) = (r.limit, s.limit) {
            r.query.each(c, |_, v| {
                out.number(p, v);
                out.push(f, Reading::flag(v < 99.5));
            });
        }
        if let Some(c) = r.energy {
            r.query.each(c, |n, mw| {
                if let Some(i) = s.power.get(n) {
                    out.number(*i, mw / 1000.0);
                }
            });
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.run = None;
    }
}

#[cfg(target_arch = "x86_64")]
fn brand() -> (String, Option<String>) {
    use std::arch::x86_64::__cpuid;
    let bytes = |r: [u32; 4]| r.map(u32::to_le_bytes).concat();
    let v = __cpuid(0);
    let vendor = match &bytes([v.ebx, v.edx, v.ecx, 0])[..12] {
        b"AuthenticAMD" => "AMD".to_owned(),
        b"GenuineIntel" => "Intel".to_owned(),
        o => String::from_utf8_lossy(o).into_owned(),
    };
    let mut name = vec![];
    if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
        for leaf in 0x8000_0002..=0x8000_0004u32 {
            let r = __cpuid(leaf);
            name.extend(bytes([r.eax, r.ebx, r.ecx, r.edx]));
        }
    }
    let name = String::from_utf8_lossy(&name).trim_matches(['\0', ' ']).to_owned();
    (if name.is_empty() { "CPU desconocida".into() } else { name }, Some(vendor))
}

#[cfg(not(target_arch = "x86_64"))]
fn brand() -> (String, Option<String>) {
    ("CPU desconocida".into(), None)
}

/// Clase de eficiencia de cada núcleo físico (0 = el tipo más eficiente). Vacío si no se sabe.
fn core_classes() -> Vec<u8> {
    let mut len = 0u32;
    // SAFETY: primera llamada solo para conocer el tamaño.
    unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, std::ptr::null_mut(), &mut len) };
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: buffer alineado y con al menos `len` bytes.
    if len == 0
        || unsafe { GetLogicalProcessorInformationEx(RelationProcessorCore, buf.as_mut_ptr().cast(), &mut len) } == 0
    {
        return vec![];
    }
    // Registros de tamaño variable: { u32 relación, u32 tamaño, u8 indicadores, u8 clase, ... }
    let words: Vec<u32> = buf.iter().flat_map(|w| [*w as u32, (*w >> 32) as u32]).collect();
    let (mut at, mut out) = (0usize, vec![]);
    while at + 2 < len as usize / 4 && words[at + 1] >= 12 {
        out.push((words[at + 2] >> 8) as u8);
        at += words[at + 1] as usize / 4;
    }
    out
}

fn cores_text(classes: &[u8]) -> String {
    let fast = classes.iter().filter(|c| Some(*c) == classes.iter().max()).count();
    match classes.len() {
        0 => "desconocido".into(),
        n if n == fast => n.to_string(),
        n => format!("{n} ({fast} de rendimiento y {} eficientes)", n - fast),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hybrid_processors_have_two_nominal_speeds() {
        let of = |v: &[(&str, f64)]| v.iter().map(|(n, v)| (n.to_string(), *v)).collect::<HashMap<_, _>>();
        let hybrid = Nominal::new(of(&[("0,0", 3400.0), ("0,1", 3400.0), ("0,2", 2500.0), ("0,3", 2500.0)]), &of(&[]));
        assert_eq!((hybrid.threads["0,0"], hybrid.threads["0,3"], hybrid.mean), (3400.0, 2500.0, 2950.0));
        assert_eq!(hybrid.text(), "3400 MHz / 2500 MHz");
        // En ahorro de energía Windows puede dar ya la frecuencia reducida.
        let saving = Nominal::new(of(&[("0,0", 1700.0)]), &of(&[("0,0", 50.0)]));
        assert_eq!((saving.mean, saving.text().as_str()), (3400.0, "3400 MHz"));
        for odd in [0.0, 100.0, 120.0] {
            assert_eq!(Nominal::new(of(&[("0,0", 1700.0)]), &of(&[("0,0", odd)])).mean, 1700.0);
        }
        assert_eq!(cores_text(&[1, 1, 0, 0, 0, 0]), "6 (2 de rendimiento y 4 eficientes)");
        assert_eq!((cores_text(&[0; 8]), cores_text(&[])), ("8".into(), "desconocido".into()));
    }

    #[test]
    fn instance_names() {
        assert_eq!(thread_key("1,15"), Some((1, 15)));
        assert_eq!((thread_key("_Total"), thread_key("0,_Total")), (None, None));
        assert_eq!(power_metric("RAPL_Package0_PKG").unwrap().0, "CPU.Power.Package");
        assert_eq!(power_metric("RAPL_Package0_Core12_CORE").unwrap().0, "CPU.Power.Core.12");
        for n in ["RAPL_Package1_PKG", "RAPL_Package0_DRAM", "_Total", "RAPL_Package0_CoreX_CORE"] {
            assert_eq!(power_metric(n), None);
        }
    }
}
