//! Conversación con el motor, en su propio hilo: la ventana nunca espera por él.

use crate::data::HOME;
use framelay_ipc::{Client, PIPE, Signal};
use framelay_osd::Row;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

const TIMEOUT: Duration = Duration::from_secs(5);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Los fotogramas llegan con retraso: se vuelve a pedir un trozo ya visto para no perder ninguno.
const OVERLAP_MS: u32 = 3000;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Engine {
    #[default]
    Connecting,
    On,
    Off(String),
}

/// Qué quiere ver la ventana ahora mismo. Vacío: nada, y el motor deja de medirlo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wish {
    pub metrics: Vec<String>,
    /// La pantalla de inicio necesita además el último minuto.
    pub history: bool,
}

/// Respuesta a una orden de la ventana.
pub struct Reply {
    pub cmd: &'static str,
    pub result: Result<Value, String>,
}

/// Lo recibido desde la última vez que miró la ventana.
#[derive(Default)]
pub struct Inbox {
    pub engine: Option<Engine>,
    pub state: Option<Value>,
    pub config: Option<Value>,
    pub devices: Option<Value>,
    pub rows: Option<(Wish, Vec<Row>)>,
    /// Historial de cada métrica de inicio.
    pub past: Vec<(usize, Value)>,
    pub frames: Option<Value>,
    pub replies: Vec<Reply>,
}

#[derive(Default)]
struct Shared {
    inbox: Inbox,
    wish: Wish,
    jobs: Vec<(&'static str, Value)>,
    launch: bool,
    stop: bool,
}

type News = Box<dyn Fn() + Send + Sync>;

pub struct Link {
    shared: Mutex<Shared>,
    wake: Signal,
    news: News,
    updates: bool,
}

impl Link {
    /// `news` avisa a la ventana. `launch`: abre el motor si no lo está. `updates`: y que busque
    /// versiones nuevas.
    pub fn start(launch: bool, updates: bool, news: News) -> io::Result<Arc<Self>> {
        let shared = Mutex::new(Shared { launch, ..Default::default() });
        let link = Arc::new(Self { shared, wake: Signal::new()?, news, updates });
        let l = link.clone();
        std::thread::Builder::new().name("motor".into()).stack_size(256 << 10).spawn(move || l.run(&l.news))?;
        Ok(link)
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn take(&self) -> Inbox {
        std::mem::take(&mut self.lock().inbox)
    }

    pub fn wish(&self, w: Wish) {
        let mut s = self.lock();
        if s.wish != w {
            s.wish = w;
            self.wake.set();
        }
    }

    pub fn ask(&self, cmd: &'static str, args: Value) {
        self.lock().jobs.push((cmd, args));
        self.wake.set();
    }

    /// Pide un permiso a Windows con el motor de intermediario. `window`: el aviso sale delante de ella.
    pub fn tool(self: &Arc<Self>, args: &'static [&'static str], window: isize) {
        let l = self.clone();
        let run = move || {
            let result = tool(args, window);
            l.lock().inbox.replies.push(Reply { cmd: "setup", result });
            (l.news)();
        };
        if std::thread::Builder::new().name("permiso".into()).stack_size(256 << 10).spawn(run).is_err() {
            let result = Err("Windows no ha dejado empezar".into());
            self.lock().inbox.replies.push(Reply { cmd: "setup", result });
        }
    }

    pub fn launch(&self) {
        self.lock().launch = true;
    }

    pub fn stop(&self) {
        self.lock().stop = true;
        self.wake.set();
    }

    fn run(&self, news: &dyn Fn()) {
        loop {
            let e = self.session(news).err();
            let mut s = self.lock();
            if s.stop {
                return;
            }
            // Lo que se pidió a un motor que ya no está no debe ejecutarse en otro.
            s.jobs.clear();
            let missing = e.as_ref().is_some_and(|e| e.kind() == io::ErrorKind::NotFound);
            let status = if missing && std::mem::take(&mut s.launch) {
                match launch(self.updates) {
                    Ok(()) => Engine::Connecting,
                    Err(e) => Engine::Off(e.to_string()),
                }
            } else {
                match e {
                    Some(e) if e.kind() == io::ErrorKind::Unsupported => Engine::Off(e.to_string()),
                    _ => Engine::Off("El motor no está abierto".into()),
                }
            };
            let wait = if status == Engine::Connecting { 150 } else { 700 };
            s.inbox.engine = Some(status);
            drop(s);
            news();
            std::thread::sleep(Duration::from_millis(wait));
        }
    }

    fn session(&self, news: &dyn Fn()) -> io::Result<()> {
        let mut c = match Client::connect(PIPE, TIMEOUT) {
            // Recién abierto tarda un instante en atender.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(300));
                Client::connect(PIPE, TIMEOUT)?
            }
            c => c?,
        };
        let ask = |c: &mut Client, cmd, args| c.request(cmd, args, TIMEOUT);
        // Los datos se piden con `watch`; de la suscripción solo interesan los cambios de estado.
        ask(&mut c, "subscribe", json!({ "period_ms": 60_000 }))?.map_err(io::Error::other)?;
        let devices = ask(&mut c, "devices", json!({}))?.ok();
        let config = ask(&mut c, "config", json!({}))?.ok();
        {
            let mut s = self.lock();
            (s.inbox.engine, s.inbox.devices, s.inbox.config) = (Some(Engine::On), devices, config);
        }
        news();
        let (mut wish, mut next, mut fresh, mut each) = (Wish::default(), Instant::now(), true, false);
        loop {
            let idle = wish.metrics.is_empty();
            let wait = if idle { Duration::from_secs(5) } else { next.saturating_duration_since(Instant::now()) };
            let e = c.event_or(&self.wake, wait)?;
            let mut new = false;
            if let Some(mut e) = e.filter(|e| e["event"] == "state") {
                let config = ask(&mut c, "config", json!({}))?.ok();
                let mut s = self.lock();
                s.inbox.state = Some(e["state"].take());
                s.inbox.config = config.or(s.inbox.config.take());
                new = true;
            }
            self.wake.clear();
            let (jobs, now, stop) = {
                let mut s = self.lock();
                (std::mem::take(&mut s.jobs), s.wish.clone(), s.stop)
            };
            if stop {
                return Ok(());
            }
            for (cmd, args) in jobs {
                let result = ask(&mut c, cmd, args)?;
                // Tras un cambio se vuelve a leer lo guardado de verdad, haya salido bien o mal.
                let config = if cmd == "edit" { ask(&mut c, "config", json!({}))?.ok() } else { None };
                let mut s = self.lock();
                s.inbox.config = config.or(s.inbox.config.take());
                s.inbox.replies.push(Reply { cmd, result });
                new = true;
            }
            if now != wish {
                fresh |= now.history && !wish.history;
                wish = now;
                next = Instant::now();
                if wish.metrics.is_empty() {
                    let _ = ask(&mut c, "watch", json!({ "metrics": [] }))?;
                }
            }
            if !wish.metrics.is_empty() && Instant::now() >= next {
                next = Instant::now() + Duration::from_millis(500);
                let rows = ask(&mut c, "watch", json!({ "metrics": wish.metrics, "period_ms": 500 }))?;
                let rows = rows.ok().and_then(|v| Vec::<Row>::deserialize(v).ok()).unwrap_or_default();
                if wish.history {
                    each = self.past(&mut c, &rows, &mut fresh, each)?;
                }
                self.lock().inbox.rows = Some((wish.clone(), rows));
                new = true;
            }
            if new {
                news();
            }
        }
    }

    /// Lo que el motor recuerda. Devuelve si ya hay fotogramas recibidos.
    fn past(&self, c: &mut Client, rows: &[Row], fresh: &mut bool, each: bool) -> io::Result<bool> {
        let mut history = |device: &str, metric: &str, ms: u32| {
            c.request("history", json!({ "device": device, "metric": metric, "window_ms": ms }), TIMEOUT)
        };
        if std::mem::take(fresh) {
            for (i, m) in HOME.iter().enumerate() {
                if let Some(s) = rows.iter().find(|r| r.request == *m).and_then(|r| r.sensor.as_ref())
                    && let Ok(h) = history(&s.device, &s.metric, 60_000)?
                {
                    self.lock().inbox.past.push((i, h));
                }
            }
            return self.past(c, rows, fresh, false);
        }
        let game = rows.iter().find(|r| r.request == HOME[0] && r.number().is_some());
        let Some(s) = game.and_then(|r| r.sensor.as_ref()) else { return Ok(false) };
        let window = if each { OVERLAP_MS } else { 60_000 };
        if let Ok(h) = history(&s.device, "Performance.Frametime.Each", window)? {
            self.lock().inbox.frames = Some(h);
        }
        Ok(true)
    }
}

fn motor() -> io::Result<Command> {
    let exe = std::env::current_exe()?.with_file_name("framelay-cli.exe");
    if !exe.is_file() {
        return Err(io::Error::other("Falta framelay-cli.exe junto a este programa"));
    }
    let mut c = Command::new(exe);
    c.creation_flags(CREATE_NO_WINDOW);
    Ok(c)
}

/// Lo que dice el motor al acabar, o por qué no ha podido.
fn tool(args: &[&str], window: isize) -> Result<Value, String> {
    let run = || -> io::Result<_> {
        let mut c = motor()?;
        c.args(args).arg("--window").arg(window.to_string());
        let c = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        // Sin esto el aviso de Windows podría quedarse parpadeando en la barra de tareas.
        // SAFETY: solo cede el turno de estar delante.
        let _ = unsafe { AllowSetForegroundWindow(c.id()) };
        c.wait_with_output()
    };
    let o = run().map_err(|e| e.to_string())?;
    let said = |b: &[u8]| String::from_utf8_lossy(b).trim().to_owned();
    if o.status.success() { Ok(said(&o.stdout).into()) } else { Err(said(&o.stderr)) }
}

/// Abre el motor y el icono junto al reloj, sin ventana. Es como vuelve tras actualizarse.
pub fn background() {
    if Client::connect(PIPE, Duration::from_secs(1)).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
        let _ = launch(true);
    }
}

/// Abre el motor, que a su vez abre el overlay. Sin ventana y sin permisos especiales.
fn launch(updates: bool) -> io::Result<()> {
    let mut c = motor()?;
    c.args(["run", "--quiet", "--overlay"]).args(updates.then_some("--updates"));
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop)
}

/// Una sola orden, sin mantener la conexión.
pub fn once(cmd: &str) -> io::Result<Result<Value, String>> {
    let args = if cmd == "quit" { json!({}) } else { json!({ "action": cmd }) };
    let cmd = if cmd == "quit" { cmd } else { "action" };
    Client::connect(PIPE, Duration::from_secs(1))?.request(cmd, args, Duration::from_secs(2))
}
