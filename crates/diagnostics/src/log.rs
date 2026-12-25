//! Registro en archivo: una línea JSON por suceso, con tamaño total limitado.

use crate::{Redactor, system};
use serde::Serialize;
use serde_json::{Map, Value};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

/// 4 archivos de 4 MiB: 16 MiB como máximo.
const FILE_BYTES: u64 = 4 << 20;
const FILES: usize = 4;
/// Un fallo que se repite sin parar no debe llenar el registro ni ocultar lo demás.
const LINES_PER_MINUTE: u32 = 200;
const MAX_LINE: usize = 16 << 10;
/// Tras un error de disco se espera antes de volver a intentarlo.
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub level: Level,
    pub event: &'static str,
    pub data: Map<String, Value>,
}

impl Entry {
    pub fn new(level: Level, event: &'static str) -> Self {
        Self { level, event, data: Map::new() }
    }

    pub fn with(mut self, key: &str, v: impl Serialize) -> Self {
        self.data.insert(key.into(), serde_json::to_value(v).unwrap_or(Value::Null));
        self
    }
}

pub struct Log {
    inner: Mutex<Inner>,
    redactor: Redactor,
    /// Impide que dos instancias roten los mismos archivos. Desaparece al cerrarse.
    _lock: File,
}

struct Inner {
    dir: PathBuf,
    limits: (u64, usize),
    file: Option<File>,
    size: u64,
    retry_at: Option<Instant>,
    minute: Instant,
    lines: u32,
    /// Líneas descartadas por exceso o por error de disco.
    lost: u64,
}

fn name(dir: &Path, i: usize) -> PathBuf {
    dir.join(if i == 0 { "hw-overlay.log".into() } else { format!("hw-overlay.{i}.log") })
}

impl Log {
    /// Junto a la configuración portátil o en `%LOCALAPPDATA%`.
    pub fn default_dir(config: &Path) -> PathBuf {
        let portable = config.file_name().is_some_and(|n| n == "hw-overlay.toml");
        match (config.parent(), std::env::var_os("LOCALAPPDATA")) {
            (Some(d), _) if portable => d.join("logs"),
            (_, Some(d)) => PathBuf::from(d).join("hw-overlay").join("logs"),
            _ => PathBuf::from("logs"),
        }
    }

    pub fn open(dir: &Path) -> io::Result<Self> {
        Self::with_limits(dir, FILE_BYTES, FILES, Redactor::current())
    }

    fn with_limits(dir: &Path, bytes: u64, files: usize, redactor: Redactor) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(dir.join("hw-overlay.lock"))?;
        let mut inner = Inner {
            dir: dir.into(),
            limits: (bytes, files.max(1)),
            file: None,
            size: 0,
            retry_at: None,
            minute: Instant::now(),
            lines: 0,
            lost: 0,
        };
        inner.reopen()?;
        Ok(Self { inner: Mutex::new(inner), redactor, _lock: lock })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn dir(&self) -> PathBuf {
        self.lock().dir.clone()
    }

    /// Nunca falla ni bloquea al motor: si no se puede escribir, se cuenta como perdida.
    pub fn write(&self, e: Entry) {
        let mut data = Value::Object(e.data);
        self.redactor.value(&mut data);
        let line = |data: &Value| {
            let v = serde_json::json!({ "time": system::utc_now(), "level": e.level, "event": e.event, "data": data });
            format!("{v}\n")
        };
        let mut l = line(&data);
        if l.len() > MAX_LINE {
            l = line(&serde_json::json!({ "truncated_bytes": l.len() }));
        }
        let mut i = self.lock();
        if i.minute.elapsed() >= Duration::from_secs(60) {
            (i.minute, i.lines) = (Instant::now(), 0);
        }
        i.lines += 1;
        if i.lines > LINES_PER_MINUTE {
            i.lost += 1;
            return;
        }
        if i.lost > 0 {
            let note = Entry::new(Level::Warn, "log_lines_lost").with("count", i.lost);
            let v = serde_json::json!({ "time": system::utc_now(), "level": note.level, "event": note.event, "data": note.data });
            if i.append(&format!("{v}\n")) {
                i.lost = 0;
            }
        }
        if !i.append(&l) {
            i.lost += 1;
        }
    }

    /// Hora de la última línea si la sesión anterior no anotó su cierre: fallo, corte de luz o
    /// proceso terminado a la fuerza.
    pub fn unclean_end(dir: &Path) -> Option<String> {
        let last = Self::tail_of(dir, 40).pop()?;
        (last["event"] != "stop").then(|| last["time"].as_str().unwrap_or_default().to_owned())
    }

    /// Últimas líneas, de la más antigua a la más reciente.
    pub fn tail(&self, lines: usize) -> Vec<Value> {
        let dir = self.dir();
        Self::tail_of(&dir, lines)
    }

    /// También sirve sin tener el registro abierto.
    pub fn tail_of(dir: &Path, lines: usize) -> Vec<Value> {
        let read = |p: PathBuf| -> io::Result<String> {
            let mut f = File::open(p)?;
            let from = f.metadata()?.len().saturating_sub(lines as u64 * 512);
            f.seek(SeekFrom::Start(from))?;
            let mut b = vec![];
            f.read_to_end(&mut b)?;
            Ok(String::from_utf8_lossy(&b).into_owned())
        };
        let text = [1, 0].map(|i| read(name(dir, i)).unwrap_or_default()).join("\n");
        let all: Vec<_> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        all[all.len().saturating_sub(lines)..].to_vec()
    }
}

impl Inner {
    fn reopen(&mut self) -> io::Result<()> {
        let mut f = File::options().read(true).append(true).create(true).open(name(&self.dir, 0))?;
        self.size = f.metadata()?.len();
        // Tras un corte de luz puede quedar una línea a medias: la siguiente empieza limpia.
        if self.size > 0 {
            let mut last = [0u8];
            f.seek(SeekFrom::End(-1))?;
            f.read_exact(&mut last)?;
            if last != *b"\n" {
                f.write_all(b"\n")?;
                self.size += 1;
            }
        }
        self.file = Some(f);
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        let n = self.limits.1;
        let _ = fs::remove_file(name(&self.dir, n - 1));
        for i in (0..n - 1).rev() {
            let _ = fs::rename(name(&self.dir, i), name(&self.dir, i + 1));
        }
        // Si otro programa impide moverlo, se vacía: el límite importa más que el contenido.
        if name(&self.dir, 0).exists() {
            File::options().write(true).truncate(true).open(name(&self.dir, 0))?;
        }
        self.reopen()
    }

    fn append(&mut self, line: &str) -> bool {
        if self.retry_at.is_some_and(|t| Instant::now() < t) {
            return false;
        }
        let run = |s: &mut Self| -> io::Result<()> {
            if s.file.is_none() {
                fs::create_dir_all(&s.dir)?;
                s.reopen()?;
            }
            if s.size > 0 && s.size + line.len() as u64 > s.limits.0 {
                s.rotate()?;
            }
            s.file.as_mut().ok_or(io::ErrorKind::NotFound)?.write_all(line.as_bytes())?;
            s.size += line.len() as u64;
            Ok(())
        };
        let ok = run(self).is_ok();
        self.retry_at = if ok { None } else { Some(Instant::now() + RETRY) };
        if !ok {
            self.file = None;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(n: &str) -> Self {
            let d = std::env::temp_dir().join(format!("hwo-log-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            Self(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn open(d: &Dir, bytes: u64) -> Log {
        Log::with_limits(&d.0, bytes, 3, Redactor::new(&[("ana", "<usuario>")])).unwrap()
    }

    fn entry(n: u32) -> Entry {
        Entry::new(Level::Info, "prueba").with("n", n).with("quien", "ana")
    }

    #[test]
    fn total_size_is_bounded_and_the_newest_lines_survive() {
        let d = Dir::new("rotate");
        let l = open(&d, 2000);
        for n in 0..150 {
            l.write(entry(n));
        }
        let sizes: Vec<_> = (0..4).filter_map(|i| Some(fs::metadata(name(&d.0, i)).ok()?.len())).collect();
        assert_eq!(sizes.len(), 3);
        assert!(sizes.iter().all(|s| *s <= 2000), "{sizes:?}");
        let t = l.tail(5);
        assert_eq!(t.iter().map(|v| v["data"]["n"].as_u64().unwrap()).collect::<Vec<_>>(), [145, 146, 147, 148, 149]);
        assert_eq!(t[0]["data"]["quien"], "<usuario>");
        assert_eq!(t[0]["time"].as_str().unwrap().len(), "2026-12-24T10:00:00.000Z".len());
    }

    #[test]
    fn a_flood_is_cut_and_counted() {
        let d = Dir::new("flood");
        let l = open(&d, 1 << 20);
        for n in 0..LINES_PER_MINUTE + 50 {
            l.write(entry(n));
        }
        assert_eq!(l.tail(9999).len(), LINES_PER_MINUTE as usize);
        l.lock().minute -= Duration::from_secs(61);
        l.write(entry(0));
        let t = l.tail(2);
        assert_eq!((t[0]["event"].as_str(), t[0]["data"]["count"].as_u64()), (Some("log_lines_lost"), Some(50)));
    }

    #[test]
    fn only_one_instance_writes_and_the_lock_is_released() {
        let d = Dir::new("lock");
        let l = open(&d, 1000);
        assert!(Log::with_limits(&d.0, 1000, 3, Redactor::new(&[])).is_err());
        drop(l);
        assert!(!d.0.join("hw-overlay.lock").exists());
        open(&d, 1000);
    }

    #[test]
    fn survives_half_written_lines_huge_entries_and_disk_errors() {
        let d = Dir::new("broken");
        fs::create_dir_all(&d.0).unwrap();
        fs::write(name(&d.0, 0), "{\"a\":1}\n{\"cort").unwrap();
        let l = open(&d, 1 << 20);
        l.write(entry(7));
        assert!(Log::unclean_end(&d.0).is_some());
        l.write(Entry::new(Level::Info, "stop"));
        assert_eq!(Log::unclean_end(&d.0), None);
        assert_eq!(Log::unclean_end(&d.0.join("nada")), None, "primera vez");
        l.write(Entry::new(Level::Error, "grande").with("x", "y".repeat(MAX_LINE)));
        let t = l.tail(9);
        assert_eq!((t.len(), t[1]["data"]["n"].as_u64()), (4, Some(7)));
        assert!(t[3]["data"]["truncated_bytes"].as_u64().unwrap() > MAX_LINE as u64);
        // Carpeta imposible: se pierde la línea, no el programa, y se anota al volver.
        l.lock().dir = d.0.join("hw-overlay.log").join("no");
        l.lock().file = None;
        l.write(entry(1));
        assert_eq!(l.lock().lost, 1);
        l.lock().dir = d.0.clone();
        l.lock().retry_at = None;
        l.write(entry(2));
        assert_eq!(l.tail(2)[0]["event"], "log_lines_lost");
    }
}
