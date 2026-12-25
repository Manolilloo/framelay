//! Un extremo del pipe. Todo es asíncrono para poder leer y escribir a la vez con un solo hilo.

use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::*,
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Threading::{CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects},
    },
};

const BLOCK: usize = 16 << 10;
/// Lo máximo que puede ocupar una respuesta del motor.
const MAX_REPLY: usize = 16 << 20;

/// Aviso entre hilos que se puede esperar junto con el pipe.
pub struct Signal(HANDLE);

// SAFETY: un evento de Windows se puede usar desde cualquier hilo.
unsafe impl Send for Signal {}
// SAFETY: igual que arriba.
unsafe impl Sync for Signal {}

impl Signal {
    pub fn new() -> io::Result<Self> {
        // SAFETY: evento sin nombre, de reinicio manual.
        let h = unsafe { CreateEventW(null(), 1, 0, null()) };
        if h.is_null() { Err(io::Error::last_os_error()) } else { Ok(Self(h)) }
    }

    pub fn set(&self) {
        // SAFETY: identificador propio.
        unsafe { SetEvent(self.0) };
    }

    pub fn clear(&self) {
        // SAFETY: identificador propio.
        unsafe { ResetEvent(self.0) };
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        // SAFETY: identificador propio y válido.
        unsafe { CloseHandle(self.0) };
    }
}

/// Espera a cualquiera de los eventos. `None` si se agota el tiempo.
pub(crate) fn wait_any(events: &[HANDLE], timeout: Option<Duration>) -> io::Result<Option<usize>> {
    // Se redondea hacia arriba: si no, el último milisegundo sería una espera activa.
    let ms = timeout.map_or(INFINITE, |t| t.as_micros().div_ceil(1000).min(INFINITE as u128 - 1) as u32);
    // SAFETY: identificadores vivos durante la llamada.
    match unsafe { WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, ms) } {
        WAIT_TIMEOUT => Ok(None),
        n if (n as usize) < events.len() => Ok(Some(n as usize)),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Operación en curso. Windows escribe aquí mientras no termine, así que no puede moverse.
struct Io {
    ov: OVERLAPPED,
    done: Signal,
    buf: [u8; BLOCK],
}

impl Io {
    fn new() -> io::Result<Box<Self>> {
        let done = Signal::new()?;
        Ok(Box::new(Self { ov: OVERLAPPED { hEvent: done.raw(), ..Default::default() }, done, buf: [0; BLOCK] }))
    }
}

#[derive(Debug, PartialEq)]
pub enum Wake {
    Line(String),
    Signal,
    Timeout,
}

pub struct Conn {
    pipe: HANDLE,
    rd: Box<Io>,
    wr: Box<Io>,
    reading: bool,
    received: Vec<u8>,
    /// Hasta dónde se ha buscado ya el final de línea.
    scanned: usize,
    max_line: usize,
}

// SAFETY: el identificador y los buffers son propios y solo los usa un hilo a la vez (`&mut`).
unsafe impl Send for Conn {}

impl Conn {
    /// Se hace dueño de un pipe conectado y abierto con `FILE_FLAG_OVERLAPPED`.
    pub(crate) fn new(pipe: HANDLE, max_line: usize) -> io::Result<Self> {
        match (Io::new(), Io::new()) {
            (Ok(rd), Ok(wr)) => Ok(Self { pipe, rd, wr, reading: false, received: vec![], scanned: 0, max_line }),
            (Err(e), _) | (_, Err(e)) => {
                // SAFETY: identificador recibido en propiedad.
                unsafe { CloseHandle(pipe) };
                Err(e)
            }
        }
    }

    fn take_line(&mut self) -> io::Result<Option<String>> {
        if let Some(n) = self.received[self.scanned..].iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.received.drain(..=self.scanned + n).collect();
            self.scanned = 0;
            let text = String::from_utf8(line).map_err(|_| io::ErrorKind::InvalidData)?;
            return Ok(Some(text.trim_end().to_owned()));
        }
        self.scanned = self.received.len();
        if self.scanned > self.max_line {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "mensaje demasiado largo"));
        }
        Ok(None)
    }

    fn start_read(&mut self) -> io::Result<()> {
        // SAFETY: buffer y estructura en memoria fija, vivos hasta que termine la lectura.
        let r = unsafe { ReadFile(self.pipe, self.rd.buf.as_mut_ptr(), BLOCK as u32, null_mut(), &mut self.rd.ov) };
        if r == 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(e);
            }
        }
        self.reading = true;
        Ok(())
    }

    fn finish(&mut self, reading: bool, wait: bool) -> io::Result<usize> {
        let io = if reading { &mut self.rd } else { &mut self.wr };
        let mut n = 0;
        // SAFETY: operación iniciada en este mismo pipe con esta estructura.
        if unsafe { GetOverlappedResult(self.pipe, &io.ov, &mut n, wait as i32) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(n as usize)
    }

    /// Espera una línea, el aviso o el final del plazo. Un error significa que la conexión acabó.
    pub fn wait(&mut self, signal: Option<&Signal>, timeout: Option<Duration>) -> io::Result<Wake> {
        let end = timeout.map(|t| Instant::now() + t);
        loop {
            if let Some(l) = self.take_line()? {
                return Ok(Wake::Line(l));
            }
            if !self.reading {
                self.start_read()?;
            }
            let events = [self.rd.done.raw(), signal.map_or(null_mut(), Signal::raw)];
            let left = end.map(|e| e.saturating_duration_since(Instant::now()));
            match wait_any(&events[..1 + signal.is_some() as usize], left)? {
                Some(0) => {
                    self.reading = false;
                    let n = self.finish(true, false)?;
                    self.received.extend_from_slice(&self.rd.buf[..n]);
                }
                Some(_) => return Ok(Wake::Signal),
                None => return Ok(Wake::Timeout),
            }
        }
    }

    /// Envía un mensaje. Si el otro extremo no lee, falla al acabar el plazo en vez de esperar siempre.
    pub fn send(&mut self, v: &Value, timeout: Duration) -> io::Result<()> {
        let data = format!("{v}\n");
        let end = Instant::now() + timeout;
        for part in data.as_bytes().chunks(BLOCK) {
            self.wr.buf[..part.len()].copy_from_slice(part);
            // SAFETY: buffer y estructura en memoria fija; no se sale de aquí con la escritura en curso.
            let r =
                unsafe { WriteFile(self.pipe, self.wr.buf.as_ptr(), part.len() as u32, null_mut(), &mut self.wr.ov) };
            if r == 0 {
                let e = io::Error::last_os_error();
                if e.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(e);
                }
            }
            if wait_any(&[self.wr.done.raw()], Some(end.saturating_duration_since(Instant::now())))?.is_none() {
                // SAFETY: se cancela la escritura propia y se espera a que Windows suelte el buffer.
                unsafe { CancelIoEx(self.pipe, &self.wr.ov) };
                let _ = self.finish(false, true);
                return Err(io::ErrorKind::TimedOut.into());
            }
            if self.finish(false, false)? != part.len() {
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        Ok(())
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        // SAFETY: antes de liberar los buffers hay que esperar a que Windows deje de usarlos.
        unsafe {
            if self.reading {
                CancelIoEx(self.pipe, &self.rd.ov);
                let _ = self.finish(true, true);
            }
            CloseHandle(self.pipe);
        }
    }
}

/// Extremo de quien muestra los datos.
pub struct Client {
    conn: Conn,
    next: u64,
    events: VecDeque<Value>,
    pub hello: Value,
}

impl Client {
    pub fn connect(pipe: &str, timeout: Duration) -> io::Result<Self> {
        let name: Vec<u16> = pipe.encode_utf16().chain([0]).collect();
        let end = Instant::now() + timeout;
        let h = loop {
            // SAFETY: cadena terminada en nulo. El servidor no puede actuar en nombre del cliente.
            let h = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    null_mut(),
                )
            };
            if h != INVALID_HANDLE_VALUE {
                break h;
            }
            let e = io::Error::last_os_error();
            // Todas las instancias ocupadas durante un momento.
            if e.raw_os_error() != Some(ERROR_PIPE_BUSY as i32) || Instant::now() >= end {
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut c = Self { conn: Conn::new(h, MAX_REPLY)?, next: 0, events: VecDeque::new(), hello: Value::Null };
        c.hello = c.event(timeout)?.ok_or(io::ErrorKind::TimedOut)?;
        if c.hello["protocol"] != crate::PROTOCOL {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "el motor es de otra versión"));
        }
        Ok(c)
    }

    /// Siguiente aviso, o `None` si no llega ninguno a tiempo.
    pub fn event(&mut self, timeout: Duration) -> io::Result<Option<Value>> {
        if let Some(v) = self.events.pop_front() {
            return Ok(Some(v));
        }
        match self.conn.wait(None, Some(timeout))? {
            Wake::Line(l) => Ok(Some(parse(&l)?)),
            _ => Ok(None),
        }
    }

    /// Como `event`, pero también vuelve, sin aviso, si se enciende la señal.
    pub fn event_or(&mut self, signal: &Signal, timeout: Duration) -> io::Result<Option<Value>> {
        if let Some(v) = self.events.pop_front() {
            return Ok(Some(v));
        }
        match self.conn.wait(Some(signal), Some(timeout))? {
            Wake::Line(l) => Ok(Some(parse(&l)?)),
            _ => Ok(None),
        }
    }

    /// Pregunta y espera su respuesta. Los avisos que lleguen entretanto se conservan.
    pub fn request(&mut self, cmd: &str, args: Value, timeout: Duration) -> io::Result<Result<Value, String>> {
        self.next += 1;
        self.conn.send(&json!({ "id": self.next, "cmd": cmd, "args": args }), timeout)?;
        let end = Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Wake::Line(l) = self.conn.wait(None, Some(left))? else { return Err(io::ErrorKind::TimedOut.into()) };
            let mut v = parse(&l)?;
            if v["id"] == self.next {
                return Ok(match v["error"].as_str() {
                    Some(e) => Err(e.to_owned()),
                    None => Ok(v["result"].take()),
                });
            }
            if !v["event"].is_null() {
                self.events.push_back(v);
            }
        }
    }
}

fn parse(l: &str) -> io::Result<Value> {
    serde_json::from_str(l).map_err(|_| io::ErrorKind::InvalidData.into())
}
