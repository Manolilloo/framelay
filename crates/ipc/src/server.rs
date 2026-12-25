//! Extremo del motor: un hilo que acepta y otro por cliente.

use crate::{Conn, PROTOCOL, Signal, Wake, conn::wait_any};
use serde_json::{Value, json};
use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::null_mut,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX},
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::*,
    },
};

const MAX_CLIENTS: usize = 8;
/// Las peticiones son cortas; algo mayor es un error o un abuso.
const MAX_REQUEST: usize = 64 << 10;
/// Un cliente que no lee durante este tiempo se desconecta.
const SEND_TIMEOUT: Duration = Duration::from_secs(2);
const PERIOD_MS: std::ops::RangeInclusive<u64> = 100..=60_000;
/// Solo el propietario y el sistema; la red, nunca.
const ACCESS: &str = "D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;OW)";

/// Lo que ofrece el motor. Se llama desde varios hilos.
pub trait Handler: Send + Sync + 'static {
    /// Número que cambia cuando cambia el estado o los datos.
    fn state_revision(&self) -> u64;
    fn data_revision(&self) -> u64;
    fn state(&self) -> Value;
    fn data(&self) -> Value;
    /// `client` identifica la conexión. No se repite.
    fn call(&self, client: u64, cmd: &str, args: &Value) -> Result<Value, String>;
    /// Ese programa se ha desconectado.
    fn gone(&self, _client: u64) {}
}

struct Shared {
    handler: Arc<dyn Handler>,
    quit: AtomicBool,
    clients: Mutex<Vec<(Weak<Signal>, JoinHandle<()>)>>,
}

impl Shared {
    fn wake_all(&self) {
        let c = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        c.iter().filter_map(|(s, _)| s.upgrade()).for_each(|s| s.set());
    }
}

pub struct Server {
    shared: Arc<Shared>,
    stop: Arc<Signal>,
    accept: Option<JoinHandle<()>>,
}

impl Server {
    /// Falla si otro programa ya usa ese nombre.
    pub fn start(pipe: &str, handler: Arc<dyn Handler>) -> io::Result<Self> {
        let first = Listener::new(pipe, true)?;
        let shared = Arc::new(Shared { handler, quit: AtomicBool::new(false), clients: Mutex::default() });
        let stop = Arc::new(Signal::new()?);
        let (s, q, pipe) = (shared.clone(), stop.clone(), pipe.to_owned());
        let run = move || accept(&s, &q, &pipe, first);
        let h = std::thread::Builder::new().name("framelay-ipc".into()).spawn(run)?;
        Ok(Self { shared, stop, accept: Some(h) })
    }

    /// Avisa de un cambio de estado para que llegue sin esperar al siguiente envío.
    pub fn notifier(&self) -> impl Fn() + Send + Sync + 'static {
        let s = Arc::downgrade(&self.shared);
        move || {
            if let Some(s) = s.upgrade() {
                s.wake_all();
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::SeqCst);
        self.stop.set();
        if let Some(h) = self.accept.take() {
            let _ = h.join();
        }
        self.shared.wake_all();
        let all = std::mem::take(&mut *self.shared.clients.lock().unwrap_or_else(|e| e.into_inner()));
        all.into_iter().for_each(|(_, h)| drop(h.join()));
    }
}

/// Instancia del pipe a la espera de un cliente.
struct Listener {
    pipe: HANDLE,
    ov: Box<OVERLAPPED>,
    ready: Signal,
    pending: bool,
}

// SAFETY: identificadores propios; solo los usa un hilo a la vez.
unsafe impl Send for Listener {}

impl Listener {
    fn new(name: &str, first: bool) -> io::Result<Self> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let (name, sddl) = (wide(name), wide(ACCESS));
        let ready = Signal::new()?;
        // SAFETY: cadenas terminadas en nulo; el descriptor se libera después de usarlo.
        let pipe = unsafe {
            let mut sd = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, null_mut())
                == 0
            {
                return Err(io::Error::last_os_error());
            }
            let sa = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd,
                bInheritHandle: 0,
            };
            let flags =
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
            let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
            let h = CreateNamedPipeW(name.as_ptr(), flags, mode, PIPE_UNLIMITED_INSTANCES, 65536, 65536, 0, &sa);
            let e = io::Error::last_os_error();
            LocalFree(sd);
            if h == INVALID_HANDLE_VALUE {
                return Err(e);
            }
            h
        };
        let ov = Box::new(OVERLAPPED { hEvent: ready.raw(), ..Default::default() });
        let mut l = Self { pipe, ov, ready, pending: false };
        // SAFETY: la estructura vive en memoria fija hasta que termine la espera.
        if unsafe { ConnectNamedPipe(l.pipe, &mut *l.ov) } == 0 {
            match io::Error::last_os_error() {
                e if e.raw_os_error() == Some(ERROR_IO_PENDING as i32) => l.pending = true,
                e if e.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => l.ready.set(),
                e => return Err(e),
            }
        }
        Ok(l)
    }

    fn into_conn(mut self) -> io::Result<Conn> {
        if std::mem::take(&mut self.pending) {
            let mut n = 0;
            // SAFETY: espera iniciada en `new`, ya señalada como terminada.
            if unsafe { GetOverlappedResult(self.pipe, &*self.ov, &mut n, 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        // El pipe cambia de dueño: `drop` no debe cerrarlo.
        Conn::new(std::mem::replace(&mut self.pipe, null_mut()), MAX_REQUEST)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if self.pipe.is_null() {
            return;
        }
        // SAFETY: se cancela la espera propia y se aguarda a que Windows suelte la estructura.
        unsafe {
            if self.pending {
                let mut n = 0;
                CancelIoEx(self.pipe, &*self.ov);
                GetOverlappedResult(self.pipe, &*self.ov, &mut n, 1);
            }
            CloseHandle(self.pipe);
        }
    }
}

fn accept(shared: &Arc<Shared>, stop: &Signal, name: &str, first: Listener) {
    let mut next = Some(first);
    let mut id = 0;
    while !shared.quit.load(Ordering::SeqCst) {
        let Some(l) = next.take() else {
            // Sin recursos en este momento: se reintenta con calma.
            next = Listener::new(name, false).ok();
            if next.is_none() {
                let _ = wait_any(&[stop.raw()], Some(Duration::from_secs(1)));
            }
            continue;
        };
        match wait_any(&[stop.raw(), l.ready.raw()], None) {
            Ok(Some(1)) => {}
            _ => return,
        }
        // Primero otra instancia a la escucha, para no perder a quien llegue mientras tanto.
        next = Listener::new(name, false).ok();
        let Ok(mut c) = l.into_conn() else { continue };
        let mut clients = shared.clients.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|(_, h)| !h.is_finished());
        if clients.len() >= MAX_CLIENTS {
            drop(clients);
            let _ = c.send(&json!({ "event": "error", "error": "demasiados programas conectados" }), SEND_TIMEOUT);
            continue;
        }
        let Ok(wake) = Signal::new().map(Arc::new) else { continue };
        let (s, w) = (shared.clone(), wake.clone());
        id += 1;
        let run = move || {
            // También si la conexión se corta por un error.
            let _ = serve(&s, &w, c, id);
            let _ = guard(|| {
                s.handler.gone(id);
                Ok(Value::Null)
            });
        };
        if let Ok(h) = std::thread::Builder::new().name("framelay-ipc-client".into()).spawn(run) {
            clients.push((Arc::downgrade(&wake), h));
        }
    }
}

struct Subscription {
    period: Duration,
    next: Instant,
    state: Option<u64>,
    data: Option<u64>,
}

/// Un cliente. Termina con error cuando se desconecta.
fn serve(shared: &Shared, wake: &Signal, mut c: Conn, id: u64) -> io::Result<()> {
    let h = &shared.handler;
    let hello = json!({ "event": "hello", "protocol": PROTOCOL, "version": env!("CARGO_PKG_VERSION") });
    c.send(&hello, SEND_TIMEOUT)?;
    let mut sub: Option<Subscription> = None;
    while !shared.quit.load(Ordering::SeqCst) {
        // Se borra antes de mirar: un cambio posterior volverá a encenderlo.
        wake.clear();
        let mut timeout = None;
        if let Some(s) = &mut sub {
            let r = h.state_revision();
            let changed = s.state != Some(r);
            if changed {
                s.state = Some(r);
                c.send(
                    &json!({ "event": "state", "state": guard(|| Ok(h.state())).unwrap_or_default() }),
                    SEND_TIMEOUT,
                )?;
            }
            // Otra página u otro perfil: los datos nuevos no esperan al siguiente turno.
            if changed || Instant::now() >= s.next {
                s.next = Instant::now() + s.period;
                let r = h.data_revision();
                if changed || s.data != Some(r) {
                    s.data = Some(r);
                    c.send(
                        &json!({ "event": "data", "data": guard(|| Ok(h.data())).unwrap_or_default() }),
                        SEND_TIMEOUT,
                    )?;
                }
            }
            timeout = Some(s.next.saturating_duration_since(Instant::now()));
        }
        // La orden de parar pudo llegar entre la comprobación y el borrado del aviso.
        if shared.quit.load(Ordering::SeqCst) {
            break;
        }
        let Wake::Line(l) = c.wait(Some(wake), timeout)? else { continue };
        let q: Value = serde_json::from_str(&l).unwrap_or_default();
        let (cmd, args) = (q["cmd"].as_str().unwrap_or_default(), &q["args"]);
        let r = match cmd {
            "" => Err("petición no válida".into()),
            "subscribe" => {
                let ms = args["period_ms"].as_u64().unwrap_or(500).clamp(*PERIOD_MS.start(), *PERIOD_MS.end());
                let period = Duration::from_millis(ms);
                sub = Some(Subscription { period, next: Instant::now(), state: None, data: None });
                Ok(json!({ "period_ms": ms }))
            }
            "unsubscribe" => {
                sub = None;
                Ok(Value::Null)
            }
            _ => guard(|| h.call(id, cmd, args)),
        };
        let reply = match r {
            Ok(v) => json!({ "id": q["id"], "result": v }),
            Err(e) => json!({ "id": q["id"], "error": e }),
        };
        c.send(&reply, SEND_TIMEOUT)?;
    }
    Ok(())
}

/// Un fallo interno al responder no debe cerrar la conexión ni el motor.
fn guard(f: impl FnOnce() -> Result<Value, String>) -> Result<Value, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("error interno".into()))
}
