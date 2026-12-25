//! Temperatura de CPU, ventiladores y voltajes de la placa mediante el auxiliar opcional
//! `framelay-sensors.exe` (LibreHardwareMonitor + PawnIO). El motor solo lee: nunca envía órdenes.

use crate::util::{Describe, Handle, from_wide, wide};
use framelay_metrics::*;
use framelay_provider_api::*;
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT},
        IsWellKnownSid, OWNER_SECURITY_INFORMATION, WinBuiltinAdministratorsSid, WinLocalSystemSid,
    },
    Storage::FileSystem::SECURITY_IDENTIFICATION,
    System::{
        Pipes::GetNamedPipeServerProcessId,
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
};

pub const ID: &str = "librehardwaremonitor";
const PIPE: &str = r"\\.\pipe\framelay-sensors";
const GROUP: PollGroup = PollGroup("board-lhm");
/// El auxiliar envía cada segundo.
const SILENCE: Duration = Duration::from_secs(5);
/// Lo que tarda en abrirse.
const WAKING: Duration = Duration::from_secs(4);
const MAX_LINE: usize = 1 << 20;

#[derive(Deserialize, Clone, Debug)]
struct Raw {
    hardware: String,
    id: String,
    #[serde(rename = "type")]
    kind: String,
    name: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Hello {
    protocol: u32,
    pub access: String,
    pub pawnio: Option<String>,
    pub admin: bool,
    sensors: Vec<Raw>,
}

#[derive(Deserialize)]
struct Values {
    values: Vec<Option<f64>>,
}

/// Qué valores son creíbles. Sin acceso al hardware, LibreHardwareMonitor entrega ceros y
/// voltajes de 1,55 V en lugar de un error.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Check {
    Temperature,
    Power,
    /// Voltaje solicitado por la CPU, no medido.
    Vid,
    Voltage,
    Fan,
    Percent,
}

impl Check {
    fn accepts(self, v: f64) -> bool {
        match self {
            Self::Temperature => v > 0.0 && v < 125.0,
            Self::Power => v > 0.0 && v < 2000.0,
            Self::Vid => v > 0.0 && v < 1.549,
            Self::Voltage => v > 0.0 && v < 20.0,
            Self::Fan => (0.0..30_000.0).contains(&v),
            Self::Percent => (0.0..=100.0).contains(&v),
        }
    }
}

#[derive(Debug, PartialEq)]
struct Mapped {
    device: &'static str,
    category: Category,
    metric: String,
    name: String,
    unit: Unit,
    check: Check,
}

/// Solo letras y cifras, como exigen los nombres de métrica.
fn slug(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// Número tras `#`, como en «Core #3». Se publica desde 0, igual que el resto del motor.
fn number(name: &str) -> Option<u32> {
    let digits: String = name.split_once('#')?.1.chars().take_while(char::is_ascii_digit).collect();
    digits.parse::<u32>().ok()?.checked_sub(1)
}

fn map(s: &Raw) -> Option<Mapped> {
    let cpu = |metric: String, name: String, unit, check| {
        Some(Mapped { device: "cpu:0", category: Category::Cpu, metric, name, unit, check })
    };
    let n = s.name.as_str();
    if s.hardware == "Cpu" {
        // Solo el primer procesador: los demás no se pueden emparejar todavía con el motor.
        if !s.id.split('/').nth(2).is_some_and(|i| i == "0") {
            return None;
        }
        return match s.kind.as_str() {
            "Temperature" if n.contains("Distance") => None,
            "Temperature" => match n {
                "Core (Tctl/Tdie)" | "Core (Tdie)" | "Core (Tctl)" | "CPU Package" => cpu(
                    "CPU.Temperature.Package".into(),
                    "Temperatura del paquete".into(),
                    Unit::Celsius,
                    Check::Temperature,
                ),
                _ => {
                    if let Some(i) = n.strip_prefix("CCD").and_then(|r| r.split(' ').next()?.parse::<u32>().ok()) {
                        let m = format!("CPU.Temperature.CCD.{}", i.checked_sub(1)?);
                        return cpu(m, format!("Temperatura del CCD {}", i - 1), Unit::Celsius, Check::Temperature);
                    }
                    let i = number(n)?;
                    // En CPU híbridas la numeración se repite por tipo de núcleo.
                    let kind = if n.starts_with("E-Core") { "Efficient." } else { "" };
                    let label = if kind.is_empty() { "núcleo" } else { "núcleo eficiente" };
                    cpu(
                        format!("CPU.Temperature.Core.{kind}{i}"),
                        format!("Temperatura del {label} {i}"),
                        Unit::Celsius,
                        Check::Temperature,
                    )
                }
            },
            "Power" if matches!(n, "Package" | "CPU Package") => {
                cpu("CPU.Power.Package".into(), "Consumo del paquete".into(), Unit::Watt, Check::Power)
            }
            "Voltage" if matches!(n, "Core (SVI2 TFN)" | "CPU Core") => {
                cpu("CPU.Voltage".into(), "Voltaje".into(), Unit::Volt, Check::Voltage)
            }
            "Voltage" if n.ends_with("VID") => {
                let i = number(n)?;
                let name = format!("Voltaje solicitado, núcleo {i}");
                cpu(format!("CPU.Voltage.Requested.{i}"), name, Unit::Volt, Check::Vid)
            }
            _ => None,
        };
    }
    if !matches!(s.hardware.as_str(), "Motherboard" | "SuperIO" | "EmbeddedController") {
        return None;
    }
    let key = slug(n);
    let (metric, unit, check) = match s.kind.as_str() {
        "Temperature" => (format!("Board.Temperature.{key}"), Unit::Celsius, Check::Temperature),
        "Fan" => (format!("Board.Fan.{key}.Speed"), Unit::Rpm, Check::Fan),
        "Control" => (format!("Board.Fan.{key}.Percent"), Unit::Percent, Check::Percent),
        "Voltage" => (format!("Board.Voltage.{key}"), Unit::Volt, Check::Voltage),
        _ => return None,
    };
    (!key.is_empty()).then(|| Mapped {
        device: "board:0",
        category: Category::Board,
        metric,
        name: n.into(),
        unit,
        check,
    })
}

struct Sensor {
    /// Posición en los mensajes del auxiliar.
    at: usize,
    idx: SensorIdx,
    check: Check,
    cpu: bool,
    /// Un conector vacío marca 0 RPM: hasta verlo girar no se afirma que haya un ventilador.
    seen: bool,
}

/// Traduce una lectura completa. Si la temperatura del procesador no es creíble, tampoco lo es
/// ningún otro dato suyo: el auxiliar no está llegando al hardware.
fn readings(sensors: &mut [Sensor], package: Option<usize>, v: &[Option<f64>]) -> Vec<(SensorIdx, Reading)> {
    let at = |i: usize| v.get(i).copied().flatten();
    let cpu_ok = package.is_none_or(|i| at(i).is_some_and(|t| Check::Temperature.accepts(t)));
    let one = |s: &mut Sensor| {
        let value = at(s.at).filter(|v| s.check.accepts(*v) && (cpu_ok || !s.cpu));
        s.seen |= s.check != Check::Fan || value.is_some_and(|v| v > 0.0);
        (s.idx, value.filter(|_| s.seen).map_or(Reading::SensorUnavailable, Reading::number))
    };
    sensors.iter_mut().map(one).collect()
}

#[derive(Default)]
struct Feed {
    hello: Option<Hello>,
    /// La lista de sensores ha cambiado desde el arranque.
    replaced: bool,
    values: Option<Vec<Option<f64>>>,
    at: Option<Instant>,
    ended: Option<String>,
}

fn lock(f: &Mutex<Feed>) -> std::sync::MutexGuard<'_, Feed> {
    f.lock().unwrap_or_else(|e| e.into_inner())
}

fn read_all(pipe: File, feed: &Mutex<Feed>, quit: &AtomicBool) -> String {
    let mut r = BufReader::new(pipe);
    let mut line = Vec::new();
    while !quit.load(Ordering::Relaxed) {
        line.clear();
        let mut limited = std::io::Read::take(&mut r, MAX_LINE as u64);
        match limited.read_until(b'\n', &mut line) {
            Ok(0) => return "el auxiliar se ha cerrado".into(),
            Err(e) => return format!("el auxiliar se ha cerrado ({e})"),
            Ok(_) if line.last() != Some(&b'\n') => return "mensaje incompleto del auxiliar".into(),
            Ok(_) => {}
        }
        let mut f = lock(feed);
        if let Ok(v) = serde_json::from_slice::<Values>(&line) {
            f.values = Some(v.values);
            f.at = Some(Instant::now());
        } else if let Ok(h) = serde_json::from_slice::<Hello>(&line) {
            f.replaced = f.hello.is_some();
            f.hello = Some(h);
            f.at = Some(Instant::now());
        } else {
            return "mensaje desconocido del auxiliar".into();
        }
    }
    String::new()
}

/// Lo que es propiedad del sistema o de los administradores no lo ha podido crear un programa normal.
fn from_administrator(pipe: &File) -> bool {
    let mut owner = std::ptr::null_mut();
    let mut whole = std::ptr::null_mut();
    let null = std::ptr::null_mut();
    // SAFETY: `owner` apunta dentro de `whole`, que se libera al acabar.
    unsafe {
        let h = pipe.as_raw_handle().cast();
        let r = GetSecurityInfo(
            h,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null,
            null.cast(),
            null.cast(),
            &mut whole,
        );
        let known = [WinLocalSystemSid, WinBuiltinAdministratorsSid];
        let yes = r == 0 && !owner.is_null() && known.into_iter().any(|k| IsWellKnownSid(owner, k) != 0);
        LocalFree(whole);
        yes
    }
}

/// Otro programa podría crear antes un pipe con el mismo nombre y dar datos falsos.
fn served_by(pipe: &File, expected: &Path) -> bool {
    let (mut pid, mut path, mut n) = (0, vec![0u16; 32_768], 32_768u32);
    // SAFETY: identificadores válidos, y buffer y tamaño reales.
    let ok = unsafe {
        GetNamedPipeServerProcessId(pipe.as_raw_handle().cast(), &mut pid) != 0
            && Handle::valid(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid))
                .is_some_and(|h| QueryFullProcessImageNameW(h.0, 0, path.as_mut_ptr(), &mut n) != 0)
    };
    let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
    ok && same(Path::new(&from_wide(&path)), expected)
}

fn connect(pipe: &str, exe: &Path) -> Result<File, String> {
    // Con este nivel, el servidor no puede actuar en nombre de quien se conecta.
    let f = File::options()
        .read(true)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(pipe)
        .map_err(|_| "el auxiliar de sensores no está en marcha".to_owned())?;
    if from_administrator(&f) || served_by(&f, exe) {
        Ok(f)
    } else {
        Err("otro programa usa el canal del auxiliar; se ignora".into())
    }
}

/// Por qué no hay lecturas, en palabras.
pub fn explain(h: &Hello) -> Option<&'static str> {
    match h.access.as_str() {
        "ok" => None,
        "missing" => Some("PawnIO no está instalado"),
        "denied" => Some("el auxiliar necesita ejecutarse como administrador"),
        _ => Some("PawnIO está instalado, pero su driver no responde"),
    }
}

/// Pregunta una vez al auxiliar, para informar de su estado.
pub fn status(exe: &Path) -> Result<Hello, String> {
    let mut line = String::new();
    BufReader::new(connect(PIPE, exe)?).read_line(&mut line).map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|_| "respuesta desconocida del auxiliar".into())
}

pub struct Lhm {
    exe: fn() -> Option<PathBuf>,
    wake: fn() -> bool,
    pipe: String,
    run: Option<Run>,
}

struct Run {
    feed: Arc<Mutex<Feed>>,
    quit: Arc<AtomicBool>,
    sensors: Vec<Sensor>,
    package: Option<usize>,
}

impl Lhm {
    pub fn new(exe: fn() -> Option<PathBuf>, wake: fn() -> bool) -> Self {
        Self { exe, wake, pipe: PIPE.into(), run: None }
    }

    /// Si no está abierto y se puede abrir, lo abre y le da tiempo.
    fn open(&self, exe: &Path) -> Result<File, String> {
        let first = connect(&self.pipe, exe);
        if first.is_ok() || !(self.wake)() {
            return first;
        }
        let end = Instant::now() + WAKING;
        loop {
            let r = connect(&self.pipe, exe);
            if r.is_ok() || Instant::now() > end {
                return r;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Provider for Lhm {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            // Por debajo de las fuentes propias: solo aporta lo que ellas no tienen.
            priority: 30,
            needs_admin: true,
            optional: Some("temperatura del procesador, ventiladores y placa"),
            groups: vec![GroupSpec::new(GROUP, 1000, 1000)],
            call_timeout: Duration::from_secs(10),
        }
    }

    fn probe(&mut self) -> Compatibility {
        match (self.exe)() {
            Some(p) if p.is_file() => Compatibility::Compatible,
            _ => Compatibility::NotCompatible("el auxiliar de sensores no está instalado (es opcional)".into()),
        }
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let exe = (self.exe)().ok_or_else(|| ProviderError::Fatal("sin auxiliar".into()))?;
        let file = self.open(&exe).map_err(ProviderError::Fatal)?;
        let (feed, quit) = (Arc::new(Mutex::new(Feed::default())), Arc::new(AtomicBool::new(false)));
        let (f, q) = (feed.clone(), quit.clone());
        let reader = move || {
            let why = read_all(file, &f, &q);
            lock(&f).ended = Some(why);
        };
        std::thread::Builder::new()
            .name("framelay-lhm-io".into())
            .spawn(reader)
            .map_err(|e| ProviderError::Fatal(format!("sin hilo de lectura: {e}")))?;
        self.run = Some(Run { feed: feed.clone(), quit, sensors: vec![], package: None });
        let end = Instant::now() + SILENCE;
        let hello = loop {
            let mut f = lock(&feed);
            if let Some(h) = f.hello.clone() {
                f.replaced = false;
                break h;
            }
            if let Some(w) = &f.ended {
                return Err(ProviderError::Fatal(w.clone()));
            }
            drop(f);
            if Instant::now() > end {
                return Err(ProviderError::Fatal("el auxiliar no responde".into()));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if hello.protocol != 1 {
            return Err(ProviderError::Fatal("el auxiliar es de otra versión".into()));
        }
        if let Some(w) = explain(&hello) {
            return Err(ProviderError::Fatal(w.into()));
        }
        let mut out = Discovery::default();
        let (mut used, mut sensors, mut package) = (HashSet::new(), vec![], None);
        for (at, raw) in hello.sensors.iter().enumerate() {
            let Some(mut m) = map(raw) else { continue };
            // Algunas placas repiten nombres.
            let base = m.metric.clone();
            for i in 2.. {
                if used.insert(m.metric.clone()) {
                    break;
                }
                m.metric = format!("{base}.{i}");
            }
            let id = DeviceId::new(m.device);
            let d = Describe { device: &id, category: m.category, group: GROUP };
            if m.metric == "CPU.Temperature.Package" {
                package = Some(at);
            }
            let idx = out.sensor(d.number(m.metric, m.name, m.unit));
            sensors.push(Sensor { at, idx, check: m.check, cpu: m.category == Category::Cpu, seen: false });
        }
        if let Some(r) = &mut self.run {
            (r.sensors, r.package) = (sensors, package);
        }
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let r = self.run.as_mut().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        let f = lock(&r.feed);
        if let Some(w) = &f.ended {
            return Err(ProviderError::Fatal(w.clone()));
        }
        if f.replaced {
            return Err(ProviderError::TopologyChanged);
        }
        if f.at.is_none_or(|t| t.elapsed() > SILENCE) {
            return Err(ProviderError::Fatal("el auxiliar no responde".into()));
        }
        // Justo después de conectar aún no hay valores.
        let Some(v) = &f.values else { return Ok(()) };
        for (i, reading) in readings(&mut r.sensors, r.package, v) {
            out.push(i, reading);
        }
        Ok(())
    }

    fn stop(&mut self) {
        // El hilo lector termina con el siguiente mensaje, como mucho un segundo después.
        if let Some(r) = self.run.take() {
            r.quit.store(true, Ordering::Relaxed);
        }
    }
}

/// La misma señal que usa LibreHardwareMonitor: su entrada en la lista de programas instalados.
fn driver_installed() -> bool {
    use windows_sys::Win32::System::Registry::*;
    let name = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO");
    [KEY_WOW64_64KEY, KEY_WOW64_32KEY].into_iter().any(|view| {
        let mut k = std::ptr::null_mut();
        // SAFETY: cadena terminada en nulo; la clave se cierra si se ha abierto.
        unsafe {
            let ok = RegOpenKeyExW(HKEY_LOCAL_MACHINE, name.as_ptr(), 0, KEY_QUERY_VALUE | view, &mut k) == 0;
            if ok {
                RegCloseKey(k);
            }
            ok
        }
    })
}

/// Cualquier programa del usuario puede cambiar lo que hay en la carpeta del auxiliar y, con ello,
/// lo que se ejecutará como administrador. En «Archivos de programa» no ocurre.
pub fn unprotected(exe: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{FILE_ADD_FILE, FILE_FLAG_BACKUP_SEMANTICS};
    // Solo pide el permiso; no escribe nada.
    let ask = |d: &Path| File::options().access_mode(FILE_ADD_FILE).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(d);
    exe.parent().is_none_or(|d| ask(d).is_ok())
}

/// Abre el auxiliar pidiendo permiso de administrador con el aviso normal de Windows. Si no
/// serviría de nada, no lo pide.
pub fn launch(exe: &Path) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_HIDE};
    if !driver_installed() {
        return Err("PawnIO no está instalado. Sin él, el auxiliar no puede leer nada: no se pide permiso".into());
    }
    let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
    let null = std::ptr::null();
    // SAFETY: cadenas terminadas en nulo; los demás argumentos son opcionales.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), null, null, SW_HIDE) };
    if r as usize > 32 { Ok(()) } else { Err("no se ha iniciado: permiso denegado o archivo no válido".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, os::windows::io::FromRawHandle};
    use windows_sys::Win32::{Storage::FileSystem::PIPE_ACCESS_OUTBOUND, System::Pipes::*};

    fn raw(hardware: &str, kind: &str, name: &str) -> Raw {
        let id = if hardware == "Cpu" { "/amdcpu/0/x/0" } else { "/lpc/nct6687d/0/x/0" };
        Raw { hardware: hardware.into(), id: id.into(), kind: kind.into(), name: name.into() }
    }

    fn metric(hardware: &str, kind: &str, name: &str) -> Option<String> {
        map(&raw(hardware, kind, name)).map(|m| m.metric)
    }

    #[test]
    fn names_from_amd_intel_and_boards() {
        for (h, k, n, want) in [
            ("Cpu", "Temperature", "Core (Tctl/Tdie)", Some("CPU.Temperature.Package")),
            ("Cpu", "Temperature", "CPU Package", Some("CPU.Temperature.Package")),
            ("Cpu", "Temperature", "CCD1 (Tdie)", Some("CPU.Temperature.CCD.0")),
            ("Cpu", "Temperature", "CPU Core #3", Some("CPU.Temperature.Core.2")),
            ("Cpu", "Temperature", "P-Core #1", Some("CPU.Temperature.Core.0")),
            ("Cpu", "Temperature", "E-Core #1", Some("CPU.Temperature.Core.Efficient.0")),
            ("Cpu", "Temperature", "CPU Core #3 Distance to TjMax", None),
            ("Cpu", "Temperature", "CCDs Max (Tdie)", None),
            ("Cpu", "Temperature", "Core Average", None),
            ("Cpu", "Power", "Package", Some("CPU.Power.Package")),
            ("Cpu", "Power", "Core #1 (SMU)", None),
            ("Cpu", "Voltage", "Core #1 VID", Some("CPU.Voltage.Requested.0")),
            ("SuperIO", "Fan", "CPU Fan", Some("Board.Fan.CPUFan.Speed")),
            ("SuperIO", "Control", "System Fan #1", Some("Board.Fan.SystemFan1.Percent")),
            ("SuperIO", "Voltage", "+12V", Some("Board.Voltage.12V")),
            ("EmbeddedController", "Temperature", "VRM MOS", Some("Board.Temperature.VRMMOS")),
            ("GpuNvidia", "Temperature", "GPU Core", None),
            ("SuperIO", "Voltage", "+", None),
        ] {
            assert_eq!(metric(h, k, n).as_deref(), want, "{h} {k} {n}");
        }
        let second = Raw { id: "/amdcpu/1/x/0".into(), ..raw("Cpu", "Power", "Package") };
        assert_eq!(map(&second), None);
    }

    fn sensors() -> Vec<Sensor> {
        let s = |at, check, cpu| Sensor { at, idx: SensorIdx(at as u32), check, cpu, seen: false };
        vec![
            s(0, Check::Temperature, true),
            s(1, Check::Power, true),
            s(2, Check::Vid, true),
            s(3, Check::Fan, false),
            s(4, Check::Temperature, false),
        ]
    }

    fn numbers(s: &mut [Sensor], v: &[Option<f64>]) -> Vec<Option<f64>> {
        readings(s, Some(0), v).into_iter().map(|(_, r)| r.as_number()).collect()
    }

    /// Lo que LibreHardwareMonitor 0.9.6 devuelve de verdad en este equipo sin PawnIO.
    #[test]
    fn false_values_without_the_driver_are_discarded() {
        assert_eq!(numbers(&mut sensors(), &[Some(0.0), Some(0.0), Some(1.55), None, None]), [None; 5]);
        // Aunque algún dato suelto parezca creíble, sin temperatura no se acepta.
        assert_eq!(numbers(&mut sensors(), &[Some(0.0), Some(80.0), Some(1.1), None, None]), [None; 5]);
    }

    #[test]
    fn valid_values_pass_and_empty_fan_headers_stay_unavailable() {
        let mut s = sensors();
        let mut get = |fan| numbers(&mut s, &[Some(62.5), Some(80.0), Some(1.1), Some(fan), Some(127.0)]);
        assert_eq!(get(0.0), [Some(62.5), Some(80.0), Some(1.1), None, None]);
        assert_eq!(get(900.0)[3], Some(900.0));
        assert_eq!(get(0.0)[3], Some(0.0), "un ventilador conocido sí puede estar parado");
        assert_eq!(numbers(&mut s, &[Some(62.5)])[1], None, "mensaje más corto de lo esperado");
    }

    /// Servidor de pruebas: envía las líneas y mantiene la conexión hasta que se suelta el canal.
    fn serve(name: &str, lines: Vec<String>) -> std::sync::mpsc::Sender<()> {
        let n = wide(name);
        // SAFETY: cadena terminada en nulo; el identificador pasa a ser propiedad de `File`.
        let mut f = unsafe {
            let h =
                CreateNamedPipeW(n.as_ptr(), PIPE_ACCESS_OUTBOUND, PIPE_TYPE_BYTE, 1, 65536, 0, 0, std::ptr::null());
            assert!(Handle::valid(h).map(std::mem::forget).is_some());
            File::from_raw_handle(h.cast())
        };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: pipe propio; espera al cliente.
            unsafe { ConnectNamedPipe(f.as_raw_handle().cast(), std::ptr::null_mut()) };
            for l in lines {
                f.write_all(format!("{l}\n").as_bytes()).unwrap();
            }
            let _ = rx.recv();
        });
        tx
    }

    fn provider(test: &str) -> Lhm {
        let pipe = format!(r"\\.\pipe\framelay-test-{}-{test}", std::process::id());
        Lhm { exe: || std::env::current_exe().ok(), pipe, wake: || false, run: None }
    }

    fn hello(access: &str, names: &[(&str, &str)]) -> String {
        let s: Vec<_> = names
            .iter()
            .map(|(k, n)| serde_json::json!({ "hardware": "Cpu", "id": "/amdcpu/0/x", "type": k, "name": n }))
            .collect();
        serde_json::json!({ "protocol": 1, "access": access, "pawnio": null, "admin": false, "sensors": s }).to_string()
    }

    fn poll_until(p: &mut Lhm, f: impl Fn(&Result<(), ProviderError>, &[(SensorIdx, Reading)]) -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let mut sink = SampleSink::default();
            let r = p.poll(GROUP, &mut sink);
            if f(&r, &sink.drain().collect::<Vec<_>>()) {
                return;
            }
            assert!(Instant::now() < end, "tiempo agotado: {r:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn whole_session_and_closing() {
        let mut p = provider("session");
        let h = hello("ok", &[("Power", "Package"), ("Temperature", "Core (Tctl/Tdie)"), ("Load", "CPU Total")]);
        let s = serve(&p.pipe, vec![h, r#"{"values":[75.5,61.0,3.0]}"#.into()]);
        let d = p.start().unwrap();
        assert_eq!(d.sensors.len(), 2, "la carga ya la mide el motor");
        poll_until(&mut p, |_, v| v == [(SensorIdx(0), Reading::number(75.5)), (SensorIdx(1), Reading::number(61.0))]);
        drop(s);
        poll_until(&mut p, |r, _| matches!(r, Err(ProviderError::Fatal(m)) if m.contains("cerrado")));
        p.stop();
        assert!(matches!(p.start(), Err(ProviderError::Fatal(m)) if m.contains("no está en marcha")));
    }

    #[test]
    fn new_sensors_cause_a_rescan() {
        let mut p = provider("rescan");
        let list = [("Power", "Package")];
        let _s = serve(&p.pipe, vec![hello("ok", &list)]);
        p.start().unwrap();
        lock(&p.run.as_ref().unwrap().feed).replaced = true;
        poll_until(&mut p, |r, _| *r == Err(ProviderError::TopologyChanged));
        p.stop();
    }

    #[test]
    fn missing_driver_impostors_and_garbage_are_rejected() {
        for (test, line, why) in [
            ("missing", hello("missing", &[]), "PawnIO no está instalado"),
            ("denied", hello("denied", &[]), "administrador"),
            ("garbage", "<html>".into(), "desconocido"),
        ] {
            let mut p = provider(test);
            let _s = serve(&p.pipe, vec![line]);
            let r = p.start();
            assert!(matches!(&r, Err(ProviderError::Fatal(m)) if m.contains(why)), "{test}: {:?}", r.err());
            p.stop();
        }
        let mut p = provider("impostor");
        let _s = serve(&p.pipe, vec![hello("ok", &[("Power", "Package")])]);
        p.exe = || Some(r"C:\Windows\System32\cmd.exe".into());
        assert!(matches!(p.start(), Err(ProviderError::Fatal(m)) if m.contains("otro programa")));
    }

    #[test]
    fn a_folder_anyone_can_change_is_recognised() {
        assert!(unprotected(&std::env::temp_dir().join("x.exe")));
        // Con permisos de administrador, también esta se puede cambiar.
        let windows = std::env::var("SystemRoot").unwrap();
        let system = Path::new(&windows).join("System32");
        let elevated = std::fs::File::options().write(true).open(system.join("drivers/etc/hosts")).is_ok();
        assert_eq!(unprotected(&system.join("x.exe")), elevated);
    }
}
