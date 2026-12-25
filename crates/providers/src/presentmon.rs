//! Fotogramas medidos con PresentMon (Intel, MIT), ejecutado como proceso hijo.
//! No se inyecta nada en los juegos: PresentMon escucha eventos de Windows (ETW).

use crate::util::{Describe, Handle, wide};
use framelay_history::frame_stats;
use framelay_metrics::*;
use framelay_provider_api::*;
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::Read,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
    Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash},
    Storage::FileSystem::FILE_SHARE_READ,
    System::{
        JobObjects::*,
        Threading::{CREATE_NO_WINDOW, CreateMutexW},
    },
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

pub const ID: &str = "presentmon";
const GROUP: PollGroup = PollGroup("frames");
/// Nombre propio: nunca se toca la sesión de otra aplicación.
const SESSION: &str = "framelay-frames";
const SHA256: &str = "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a";

const SHORT_MS: f64 = 1000.0;
const LONG_MS: f64 = 60_000.0;
const MAX_FRAMES: usize = 65_536;
/// Fotogramas que guarda el histórico, para la gráfica: unos 50 s a 240 FPS.
const GRAPH_FRAMES: usize = 12_000;
/// Tras una pausa no interesan los fotogramas de antes.
const CATCH_UP: Duration = Duration::from_secs(5);
const SILENCE: Duration = Duration::from_secs(2);
const FORGET: Duration = Duration::from_secs(15);

/// Qué aplicación se mide. Se puede cambiar en marcha desde cualquier copia.
/// Sin proceso fijado se mide la que esté en primer plano.
#[derive(Clone, Debug, Default)]
pub struct Target(Arc<AtomicU32>);

impl Target {
    pub fn set(&self, pid: Option<u32>) {
        self.0.store(pid.unwrap_or(0), Ordering::Relaxed);
    }

    fn pid(&self) -> Option<u32> {
        match self.0.load(Ordering::Relaxed) {
            0 => foreground_pid(),
            p => Some(p),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    present: f32,
    /// `None` si el fotograma no llegó a mostrarse.
    display: Option<f32>,
    cpu_busy: Option<f32>,
    gpu_busy: Option<f32>,
    until_displayed: Option<f32>,
}

struct Chain {
    application: String,
    runtime: String,
    mode: String,
    frames: VecDeque<Frame>,
    long_ms: f64,
    seen: Instant,
    /// Instante del último fotograma. Llegan a ráfagas: se calcula sumando intervalos, no por la
    /// hora de llegada.
    at: Instant,
    /// Fotogramas llegados desde la última consulta.
    unread: usize,
}

#[derive(Default)]
struct Capture {
    chains: HashMap<(u32, String), Chain>,
    header: Option<Header>,
    ended: bool,
    /// Primeras líneas de error de PresentMon.
    message: String,
}

struct Header {
    application: usize,
    pid: usize,
    chain: usize,
    runtime: usize,
    mode: usize,
    present: usize,
    display: Option<usize>,
    cpu_busy: Option<usize>,
    gpu_busy: Option<usize>,
    until: Option<usize>,
}

impl Header {
    /// Localiza las columnas por nombre: su orden cambia entre versiones.
    fn parse(line: &str) -> Option<Self> {
        let cols: Vec<_> = line.trim_start_matches('\u{feff}').split(',').map(str::trim).collect();
        let at = |n: &str| cols.iter().position(|c| *c == n);
        Some(Self {
            application: at("Application")?,
            pid: at("ProcessID")?,
            chain: at("SwapChainAddress")?,
            runtime: at("PresentRuntime")?,
            mode: at("PresentMode")?,
            present: at("MsBetweenPresents")?,
            display: at("MsBetweenDisplayChange"),
            cpu_busy: at("MsCPUBusy"),
            gpu_busy: at("MsGPUBusy"),
            until: at("MsUntilDisplayed"),
        })
    }
}

impl Capture {
    fn line(&mut self, line: &str, now: Instant) {
        let Some(h) = &self.header else {
            self.header = Header::parse(line);
            return;
        };
        let c: Vec<_> = line.split(',').map(str::trim).collect();
        let num = |i: Option<usize>| c.get(i?)?.parse::<f32>().ok().filter(|v| v.is_finite());
        let text = |i: usize| c.get(i).copied().unwrap_or_default();
        let (Ok(pid), Some(present)) = (text(h.pid).parse::<u32>(), num(Some(h.present))) else { return };
        if present <= 0.0 {
            return; // primer fotograma: todavía no hay intervalo
        }
        let f = Frame {
            present,
            display: num(h.display).filter(|v| *v > 0.0),
            cpu_busy: num(h.cpu_busy),
            gpu_busy: num(h.gpu_busy),
            until_displayed: num(h.until),
        };
        let x = self.chains.entry((pid, text(h.chain).to_owned())).or_insert_with(|| Chain {
            application: text(h.application).to_owned(),
            runtime: String::new(),
            mode: String::new(),
            frames: VecDeque::new(),
            long_ms: 0.0,
            seen: now,
            at: now,
            unread: 0,
        });
        for (dst, src) in [(&mut x.runtime, text(h.runtime)), (&mut x.mode, text(h.mode))] {
            if dst != src {
                *dst = src.to_owned();
            }
        }
        x.seen = now;
        x.unread += 1;
        // Nunca en el futuro, y sin arrastrar retraso si se han perdido datos.
        let at = (x.at + Duration::from_secs_f64(present as f64 / 1000.0)).min(now);
        x.at = if now.saturating_duration_since(at) > SILENCE { now } else { at };
        x.frames.push_back(f);
        x.long_ms += present as f64;
        while x.frames.len() > MAX_FRAMES || (x.long_ms > LONG_MS && x.frames.len() > 1) {
            x.long_ms -= x.frames.pop_front().map_or(0.0, |f| f.present as f64);
        }
    }

    fn forget_old(&mut self, now: Instant) {
        self.chains.retain(|_, c| now.saturating_duration_since(c.seen) < FORGET);
    }

    /// Cadena de presentación con más fotogramas recientes del proceso.
    fn main_chain(&self, pid: u32, now: Instant) -> Option<&Chain> {
        self.chains
            .iter()
            .filter(|((p, _), c)| *p == pid && now.saturating_duration_since(c.seen) < SILENCE)
            .map(|(_, c)| c)
            .max_by_key(|c| c.recent().count())
    }
}

impl Chain {
    /// Los que aún no se han entregado, del más antiguo al más reciente, con su antigüedad.
    fn fresh(&self, now: Instant) -> Vec<(Duration, f64)> {
        let mut age = now.saturating_duration_since(self.at);
        let mut v = vec![];
        for f in self.frames.iter().rev().take(self.unread) {
            if age > CATCH_UP {
                break;
            }
            v.push((age, f.present as f64));
            age += Duration::from_secs_f64(f.present as f64 / 1000.0);
        }
        v.reverse();
        v
    }

    /// Fotogramas del último segundo, del más nuevo al más antiguo.
    fn recent(&self) -> impl Iterator<Item = &Frame> {
        let mut sum = 0.0;
        self.frames.iter().rev().take_while(move |f| {
            let inside = sum < SHORT_MS;
            sum += f.present as f64;
            inside
        })
    }
}

fn mean(it: impl Iterator<Item = Option<f32>>) -> Option<f64> {
    let (n, s) = it.flatten().fold((0u32, 0f64), |(n, s), v| (n + 1, s + v as f64));
    (n > 0).then(|| s / n as f64)
}

/// PresentMon escribe UTF-16 cuando su salida es una tubería; se acepta también UTF-8.
#[derive(Default)]
struct Lines {
    pending: Vec<u8>,
    utf16: Option<bool>,
}

impl Lines {
    fn feed(&mut self, data: &[u8], mut f: impl FnMut(&str)) {
        self.pending.extend_from_slice(data);
        if self.utf16.is_none() {
            if self.pending.len() < 2 {
                return;
            }
            self.utf16 = Some(self.pending.starts_with(&[0xFF, 0xFE]) || self.pending[1] == 0);
        }
        let mut start = 0;
        if self.utf16 == Some(true) {
            let units: Vec<u16> = self.pending.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            while let Some(n) = units[start..].iter().position(|c| *c == 10) {
                f(String::from_utf16_lossy(&units[start..start + n]).trim_matches(['\r', '\u{feff}']));
                start += n + 1;
            }
            start *= 2;
        } else {
            while let Some(n) = self.pending[start..].iter().position(|c| *c == 10) {
                f(String::from_utf8_lossy(&self.pending[start..start + n]).trim_matches(['\r', '\u{feff}']));
                start += n + 1;
            }
        }
        self.pending.drain(..start);
    }
}

pub struct PresentMon {
    path: Option<PathBuf>,
    target: Target,
    /// Tiempo de GPU por fotograma. Desactivado por defecto: al iniciarse esa captura
    /// se midió un tirón de 30 a 67 ms en el juego (ver docs/VERIFICACION.md).
    track_gpu: bool,
    /// Ejecutable ya comprobado. Mientras esté abierto, nadie puede cambiarlo ni sustituirlo.
    verified: Option<File>,
    run: Option<Run>,
}

struct Run {
    child: Child,
    capture: Arc<Mutex<Capture>>,
    sensors: Vec<SensorIdx>,
    scratch: Vec<f64>,
    _job: Option<Handle>,
}

/// Un punto del histórico por fotograma. Las demás métricas resumen un periodo.
const EACH: &str = "Performance.Frametime.Each";

const METRICS: [(&str, &str, Unit, ValueType); 16] = [
    ("Performance.Application", "Aplicación medida", Unit::None, ValueType::Text),
    ("Performance.FPS", "FPS presentados (1 s)", Unit::FramesPerSecond, ValueType::Number),
    ("Performance.FPS.Displayed", "FPS mostrados (1 s)", Unit::FramesPerSecond, ValueType::Number),
    ("Performance.Frametime", "Frametime medio (1 s)", Unit::Millisecond, ValueType::Number),
    ("Performance.Frametime.Max", "Frametime máximo (1 s)", Unit::Millisecond, ValueType::Number),
    ("Performance.CPUBusy", "CPU por fotograma", Unit::Millisecond, ValueType::Number),
    ("Performance.GPUBusy", "GPU por fotograma", Unit::Millisecond, ValueType::Number),
    ("Performance.DisplayLatency", "De la presentación a la pantalla", Unit::Millisecond, ValueType::Number),
    ("Performance.FPS.Average", "FPS medios (60 s)", Unit::FramesPerSecond, ValueType::Number),
    ("Performance.FPS.Low1", "1 % low (60 s)", Unit::FramesPerSecond, ValueType::Number),
    ("Performance.FPS.Low01", "0,1 % low (60 s)", Unit::FramesPerSecond, ValueType::Number),
    ("Performance.Frametime.P99", "Frametime P99 (60 s)", Unit::Millisecond, ValueType::Number),
    ("Performance.Frames", "Fotogramas en la ventana", Unit::None, ValueType::Number),
    ("Performance.Runtime", "API de presentación", Unit::None, ValueType::Text),
    ("Performance.PresentMode", "Modo de presentación", Unit::None, ValueType::Text),
    (EACH, "Frametime de cada fotograma", Unit::Millisecond, ValueType::Number),
];

impl PresentMon {
    pub fn new(path: Option<PathBuf>, target: Target, track_gpu: bool) -> Self {
        Self { path, target, track_gpu, verified: None, run: None }
    }
}

/// Abre un archivo sin dejar que otros lo modifiquen, lo muevan o lo borren.
fn open_locked(path: &Path) -> std::io::Result<File> {
    File::options().read(true).share_mode(FILE_SHARE_READ).open(path)
}

fn sha256(mut file: &File) -> Option<String> {
    let mut data = vec![];
    file.read_to_end(&mut data).ok()?;
    let mut h = [0u8; 32];
    // SAFETY: punteros y longitudes de buffers vivos.
    let r = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null_mut(),
            0,
            data.as_ptr().cast_mut(),
            data.len() as u32,
            h.as_mut_ptr(),
            32,
        )
    };
    (r == 0).then(|| h.iter().map(|b| format!("{b:02x}")).collect())
}

fn foreground_pid() -> Option<u32> {
    let mut pid = 0;
    // SAFETY: la ventana puede desaparecer; en ese caso `pid` queda a cero.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    (pid != 0).then_some(pid)
}

/// Reserva la medición para este proceso hasta que termine. No se suelta en los reinicios:
/// otra instancia podría quedarse con ella mientras PresentMon se recupera.
fn reserve_instance() -> bool {
    static OWNED: Mutex<bool> = Mutex::new(false);
    let mut owned = OWNED.lock().unwrap_or_else(|e| e.into_inner());
    if !*owned {
        let name = wide(r"Local\framelay-presentmon");
        // SAFETY: cadena terminada en nulo; GetLastError se lee justo después.
        let (h, e) = unsafe { (CreateMutexW(std::ptr::null(), 0, name.as_ptr()), GetLastError()) };
        let handle = Handle::valid(h);
        if handle.is_some() && e != ERROR_ALREADY_EXISTS {
            std::mem::forget(handle); // Windows lo cierra al terminar el proceso
            *owned = true;
        }
    }
    *owned
}

/// Garantiza que el hijo muera si nuestro proceso se cierra de golpe.
fn job_for(child: &Child) -> Option<Handle> {
    // SAFETY: estructura inicializada y tamaños reales.
    unsafe {
        let job = Handle::valid(CreateJobObjectW(std::ptr::null(), std::ptr::null()))?;
        let mut i: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const i).cast(),
            size_of_val(&i) as u32,
        ) != 0
            && AssignProcessToJobObject(job.0, child.as_raw_handle().cast()) != 0;
        ok.then_some(job)
    }
}

fn command(path: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(path);
    c.args(args).args(["--session_name", SESSION]).stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    c
}

fn reader(mut from: impl Read + Send + 'static, capture: Arc<Mutex<Capture>>, errors: bool) -> std::io::Result<()> {
    let run = move || {
        let (mut lines, mut buf) = (Lines::default(), vec![0u8; 64 << 10]);
        while let Ok(n @ 1..) = from.read(&mut buf) {
            let now = Instant::now();
            let mut c = capture.lock().unwrap_or_else(|e| e.into_inner());
            // Aquí y no al consultar: la memoria sigue acotada aunque nadie lea los FPS.
            c.forget_old(now);
            lines.feed(&buf[..n], |l| {
                if !errors {
                    c.line(l, now);
                } else if c.message.len() < 1000 && !l.trim().is_empty() {
                    c.message.push_str(l.trim());
                    c.message.push(' ');
                }
            });
        }
        if !errors {
            capture.lock().unwrap_or_else(|e| e.into_inner()).ended = true;
        }
    };
    std::thread::Builder::new().name("framelay-presentmon-io".into()).spawn(run).map(drop)
}

impl Provider for PresentMon {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: ID.into(),
            priority: 100,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(GROUP, 250, 100)],
            call_timeout: Duration::from_secs(10),
        }
    }

    fn probe(&mut self) -> Compatibility {
        match &self.path {
            None => Compatibility::NotCompatible("no se encuentra PresentMon".into()),
            Some(p) => match open_locked(p).ok().and_then(|f| Some((sha256(&f)?, f))) {
                Some((h, f)) if h == SHA256 => {
                    self.verified = Some(f);
                    Compatibility::Compatible
                }
                Some(_) => Compatibility::NotCompatible(
                    "PresentMon no coincide con la versión verificada; no se ejecuta".into(),
                ),
                None => Compatibility::NotCompatible("no se puede leer PresentMon".into()),
            },
        }
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        let path = self.path.as_ref().ok_or_else(|| ProviderError::Fatal("sin ruta".into()))?;
        if self.verified.is_none() {
            return Err(ProviderError::Fatal("PresentMon no se ha comprobado".into()));
        }
        if !reserve_instance() {
            return Err(ProviderError::Fatal("otra instancia ya está midiendo fotogramas".into()));
        }
        // `--stop_existing_session` solo afecta a nuestra sesión, si quedó huérfana.
        let mut args = vec!["--output_stdout", "--no_console_stats", "--stop_existing_session", "--no_track_input"];
        if !self.track_gpu {
            args.push("--no_track_gpu");
        }
        let mut child = command(path, &args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| ProviderError::Fatal(format!("no se pudo iniciar PresentMon: {e}")))?;
        let job = job_for(&child);
        let capture = Arc::new(Mutex::new(Capture::default()));
        let io = child.stdout.take().map(|o| reader(o, capture.clone(), false)).transpose();
        let err = child.stderr.take().map(|o| reader(o, capture.clone(), true)).transpose();
        let id = DeviceId::new("app:target");
        let d = Describe { device: &id, category: Category::Performance, group: GROUP };
        let mut out = Discovery::default();
        let sensors: Vec<_> = METRICS.iter().map(|(m, n, u, t)| out.sensor(d.typed(*m, *n, *u, *t))).collect();
        // `EACH` es la última.
        out.long.extend(sensors.last().map(|i| (*i, GRAPH_FRAMES)));
        self.run = Some(Run { child, capture, sensors, scratch: vec![], _job: job });
        io.and(err).map_err(|e| ProviderError::Fatal(format!("sin hilo de lectura: {e}")))?;
        out.devices.push(DeviceInfo {
            id,
            category: Category::Performance,
            name: "Aplicación medida".into(),
            vendor: None,
            properties: vec![],
            rank: 0,
        });
        Ok(out)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let r = self.run.as_mut().ok_or_else(|| ProviderError::Fatal("sin iniciar".into()))?;
        let mut c = r.capture.lock().unwrap_or_else(|e| e.into_inner());
        if c.ended {
            return Err(ProviderError::Fatal(format!("PresentMon se ha cerrado. {}", c.message.trim())));
        }
        let now = Instant::now();
        let Some(x) = self.target.pid().and_then(|p| c.main_chain(p, now)) else {
            r.sensors.iter().for_each(|s| out.push(*s, Reading::SensorUnavailable));
            return Ok(());
        };
        let opt = |v: Option<f64>| v.map_or(Reading::SensorUnavailable, Reading::number);
        let text = |s: &str| if s.is_empty() { Reading::SensorUnavailable } else { Reading::text(s) };

        r.scratch.clear();
        r.scratch.extend(x.recent().map(|f| f.present as f64));
        let short = frame_stats(&mut r.scratch);
        r.scratch.clear();
        r.scratch.extend(x.recent().filter_map(|f| f.display).map(f64::from));
        let shown = frame_stats(&mut r.scratch);
        r.scratch.clear();
        r.scratch.extend(x.frames.iter().map(|f| f.present as f64));
        let long = frame_stats(&mut r.scratch);
        let values = [
            text(&x.application),
            opt(short.map(|s| s.average_fps)),
            opt(shown.map(|s| s.average_fps)),
            opt(short.map(|s| s.average_ms)),
            opt(short.map(|s| s.max_ms)),
            opt(mean(x.recent().map(|f| f.cpu_busy))),
            opt(mean(x.recent().map(|f| f.gpu_busy))),
            opt(mean(x.recent().map(|f| f.until_displayed))),
            opt(long.map(|s| s.average_fps)),
            opt(long.and_then(|s| s.low_1_fps)),
            opt(long.and_then(|s| s.low_01_fps)),
            opt(long.map(|s| s.p99_ms)),
            opt(long.map(|s| s.frames as f64)),
            text(&x.runtime),
            text(&x.mode),
        ];
        r.sensors.iter().zip(values).for_each(|(s, v)| out.push(*s, v));
        let fresh = x.fresh(now);
        if let (Some(each), Some((_, last))) = (r.sensors.last(), fresh.last()) {
            fresh.iter().for_each(|(age, v)| out.past(*each, *age, *v));
            out.number(*each, *last);
        }
        // También las demás: si pasa a medirse otra, no debe entregar lo que ya es viejo.
        c.chains.values_mut().for_each(|x| x.unread = 0);
        Ok(())
    }

    fn stop(&mut self) {
        let (Some(mut r), Some(path)) = (self.run.take(), &self.path) else { return };
        // Cierre ordenado: PresentMon termina al detener su sesión y no la deja huérfana.
        let asked =
            command(path, &["--terminate_existing_session"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let end = Instant::now() + Duration::from_secs(if asked.is_ok() { 2 } else { 0 });
        while matches!(r.child.try_wait(), Ok(None)) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = r.child.kill();
        let _ = r.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentMode,MsBetweenPresents,MsBetweenDisplayChange,MsUntilDisplayed,MsCPUBusy,MsGPUBusy";

    fn row(pid: u32, chain: &str, ms: &str, shown: &str) -> String {
        format!("juego.exe,{pid},{chain},DXGI,0,Hardware: Independent Flip,{ms},{shown},12.0,3.0,NA")
    }

    fn capture(rows: &[String]) -> Capture {
        let mut c = Capture::default();
        c.line(HEAD, Instant::now());
        rows.iter().for_each(|r| c.line(r, Instant::now()));
        c
    }

    #[test]
    fn picks_the_busiest_chain_of_the_process() {
        let mut rows = vec![row(1, "0xA", "10.0", "10.0"); 50];
        rows.push(row(1, "0xB", "16.0", "16.0"));
        rows.extend(vec![row(2, "0xC", "1.0", "1.0"); 500]);
        let c = capture(&rows);
        assert_eq!(c.main_chain(1, Instant::now()).unwrap().frames.len(), 50);
        assert!(c.main_chain(3, Instant::now()).is_none());
        assert!(c.main_chain(1, Instant::now() + SILENCE).is_none(), "sin fotogramas nuevos no hay FPS");
    }

    #[test]
    fn missing_and_broken_values_are_not_zero() {
        let c = capture(&[
            row(1, "0xA", "0.0", "NA"),
            row(1, "0xA", "NA", "NA"),
            "basura".into(),
            row(1, "0xA", "8.0", "NA"),
        ]);
        let x = c.main_chain(1, Instant::now()).unwrap();
        assert_eq!(x.frames.len(), 1);
        assert_eq!((x.frames[0].display, x.frames[0].gpu_busy, x.frames[0].cpu_busy), (None, None, Some(3.0)));
    }

    #[test]
    fn every_frame_is_delivered_once_with_its_age() {
        let mut c = capture(&["5.0", "10.0", "40.0", "8.0"].map(|t| row(1, "0xA", t, "NA")));
        let now = Instant::now();
        c.chains.values_mut().for_each(|x| x.at = now);
        let ms = |v: &[(Duration, f64)]| v.iter().map(|(a, t)| (a.as_millis(), *t)).collect::<Vec<_>>();
        let key = (1, "0xA".to_owned());
        assert_eq!(ms(&c.chains[&key].fresh(now)), [(58, 5.0), (48, 10.0), (8, 40.0), (0, 8.0)]);
        c.chains.get_mut(&key).unwrap().unread = 0;
        assert!(c.chains[&key].fresh(now).is_empty());
        c.line(&row(1, "0xA", "7.0", "NA"), now);
        assert_eq!(ms(&c.chains[&key].fresh(now)), [(0, 7.0)]);
        assert!(c.chains[&key].fresh(now + CATCH_UP * 2).is_empty(), "de antes de una pausa");
        // Dos ráfagas de 50 fotogramas de 10 ms, la segunda con distinto retraso: sin huecos ni montones.
        let (mut c, ms) = (capture(&[]), Duration::from_millis);
        for (burst, late) in [(1, 0), (2, 30)] {
            for _ in 0..50 {
                c.line(&row(1, "0xA", "10.0", "NA"), now + ms(burst * 500 + late));
            }
        }
        assert_eq!(c.chains[&key].at, now + ms(1000));
        c.line(&row(1, "0xA", "10.0", "NA"), now + ms(9000));
        assert_eq!(c.chains[&key].at, now + ms(9000), "tras perder datos se vuelve a la hora real");
    }

    #[test]
    fn windows_are_bounded() {
        let c = capture(&vec![row(1, "0xA", "10.0", "10.0"); 10_000]);
        let x = c.main_chain(1, Instant::now()).unwrap();
        assert_eq!((x.frames.len(), x.recent().count()), (6000, 100));
        let c = capture(&vec![row(1, "0xA", "0.1", "NA"); 70_000]);
        assert_eq!(c.main_chain(1, Instant::now()).unwrap().frames.len(), MAX_FRAMES);
    }

    #[test]
    fn decodes_utf16_and_utf8_split_anywhere() {
        let text = "\u{feff}uno,ñ\r\ndos\r\n";
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for data in [utf16, text.trim_start_matches('\u{feff}').as_bytes().to_vec()] {
            for size in 1..data.len() {
                let (mut l, mut got) = (Lines::default(), vec![]);
                data.chunks(size).for_each(|c| l.feed(c, |s| got.push(s.to_owned())));
                assert_eq!(got, ["uno,ñ", "dos"], "bloques de {size}");
            }
        }
    }

    /// Captura real de un juego. Los valores esperados se calcularon aparte, en Python.
    #[test]
    fn real_capture_matches_independent_calculation() {
        let mut c = Capture::default();
        include_str!("../testdata/frames.csv").lines().for_each(|l| c.line(l, Instant::now()));
        let x = c.main_chain(1, Instant::now()).unwrap();
        let s = frame_stats(&mut x.frames.iter().map(|f| f.present as f64).collect()).unwrap();
        assert_eq!(s.frames, 3000);
        for (got, want) in [
            (s.average_fps, 157.15238536681642),
            (s.low_1_fps.unwrap(), 105.09964497339928),
            (s.low_01_fps.unwrap(), 35.39246706730939),
            (s.p99_ms, 7.2131),
            (s.max_ms, 66.6606),
        ] {
            assert!((got / want - 1.0).abs() < 1e-5, "{got} != {want}");
        }
    }

    #[test]
    fn unknown_header_is_rejected() {
        assert!(Header::parse("Application,ProcessID").is_none());
        assert!(Header::parse(&format!("\u{feff}{HEAD}")).is_some());
    }

    #[test]
    fn only_the_verified_file_is_executed() {
        let dir = std::env::temp_dir().join(format!("framelay-presentmon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("falso.exe");
        std::fs::write(&exe, "abc").unwrap();
        let mut p = PresentMon::new(Some(exe.clone()), Target::default(), false);
        assert!(p.start().is_err(), "sin comprobarlo no arranca");
        assert!(matches!(p.probe(), Compatibility::NotCompatible(_)));
        assert!(p.start().is_err() && p.run.is_none(), "ni si no coincide");
        // Desde que se comprueba no se puede cambiar por otro.
        let f = open_locked(&exe).unwrap();
        assert_eq!(sha256(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(std::fs::write(&exe, "otro").is_err());
        assert!(std::fs::rename(&exe, dir.join("x.exe")).is_err() && std::fs::remove_file(&exe).is_err());
        drop(f);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
