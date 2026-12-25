//! Actualizaciones: pregunta a GitHub si hay versión nueva, la descarga y la instala.
//!
//! Solo se acepta lo que lleva la firma del autor, y solo si es más nuevo que lo que hay. No envía
//! ningún dato: son descargas normales de archivos públicos.

use crate::{crypto, net, run, tool, wide};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

pub const SOURCE: &str = "https://github.com/Manolilloo/framelay/releases";
/// Parte pública de la clave que firma cada versión. La crea `tools/firma.ps1`.
const KEY: &str = "df7818521d7ff48e4bb3c17ae0228cac0d8688ef09f3695a0ffdda7f43ce1239f32fc63e8c8c347c99cb2ffec5359cd6d7be33d4363ac303b4bf5f9870b61b31";
const MANIFEST: &str = "framelay.json";
const SIGNATURE: &str = "framelay.json.sig";
/// Copia de este programa que hace el cambio: el original se sustituye.
const HELPER: &str = "framelay-actualizador.exe";
const TRIES: &str = "intentos.txt";
/// Con dos fallos seguidos deja de intentarlo sola, para no cerrar el programa una y otra vez.
const MAX_TRIES: u32 = 2;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SHARE_READ: u32 = 1;

const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 3600);
const AFTER_ERROR: Duration = Duration::from_secs(30 * 60);

type Version = [u32; 3];

fn version(s: &str) -> Option<Version> {
    let mut n = s.split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
    let v = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(v)
}

/// Cómo está puesto el programa, y por tanto qué archivo necesita.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Installed,
    Portable,
}

impl Kind {
    /// El instalador deja su desinstalador al lado.
    pub fn of(home: &Path) -> Self {
        if home.join("unins000.exe").is_file() { Self::Installed } else { Self::Portable }
    }

    fn file(self) -> &'static str {
        match self {
            Self::Installed => "Framelay-Setup.exe",
            Self::Portable => "Framelay-Portable.zip",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Item {
    size: u64,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Release {
    version: String,
    setup: Item,
    zip: Item,
}

impl Release {
    fn read(text: &[u8], signature: &[u8], key: &[u8; 64]) -> Result<Self, String> {
        if !crypto::signed(text, key, signature) {
            return Err("la versión publicada no lleva la firma de Framelay".into());
        }
        let r: Self = serde_json::from_slice(text).map_err(|_| "la ficha de la versión no se entiende")?;
        // La versión forma parte de una dirección: solo números.
        version(&r.version).ok_or("la ficha de la versión no se entiende")?;
        Ok(r)
    }

    fn item(&self, k: Kind) -> &Item {
        if k == Kind::Installed { &self.setup } else { &self.zip }
    }

    fn newer_than(&self, now: &str) -> bool {
        matches!((version(&self.version), version(now)), (Some(a), Some(b)) if a > b)
    }
}

fn key() -> [u8; 64] {
    std::array::from_fn(|i| u8::from_str_radix(&KEY[i * 2..i * 2 + 2], 16).unwrap_or(0))
}

/// Qué se está haciendo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Todavía no se ha mirado.
    #[default]
    Waiting,
    Checking,
    UpToDate,
    Downloading,
    /// Descargada y comprobada: falta instalarla.
    Ready,
    Installing,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub phase: Phase,
    /// La versión nueva, si la hay.
    pub version: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
struct Inner {
    status: Status,
    auto: bool,
    asked: bool,
    stop: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, phase: Phase, version: Option<String>, error: Option<String>) {
        self.lock().status = Status { phase, version, error };
    }
}

/// Dónde está cada cosa.
#[derive(Clone, Debug)]
pub struct Order {
    /// Dirección de las versiones publicadas.
    pub source: String,
    /// Carpeta de trabajo: solo contiene la descarga.
    pub work: PathBuf,
    /// Carpeta del programa.
    pub home: PathBuf,
    pub now: String,
}

pub struct Updater {
    shared: Arc<Shared>,
    order: Order,
}

impl Updater {
    /// Mira de vez en cuando en un hilo aparte, casi siempre dormido.
    pub fn start(order: Order, auto: bool) -> io::Result<Self> {
        let shared = Arc::new(Shared { inner: Mutex::new(Inner { auto, ..Default::default() }), wake: Condvar::new() });
        let (s, o) = (shared.clone(), order.clone());
        std::thread::Builder::new().name("framelay-update".into()).spawn(move || watch(&s, &o))?;
        Ok(Self { shared, order })
    }

    pub fn status(&self) -> Status {
        self.shared.lock().status.clone()
    }

    pub fn set_auto(&self, yes: bool) {
        let mut i = self.shared.lock();
        if std::mem::replace(&mut i.auto, yes) != yes {
            self.shared.wake.notify_all();
        }
    }

    /// Mira ahora mismo, aunque estén desactivadas.
    pub fn check_now(&self) {
        self.shared.lock().asked = true;
        self.shared.wake.notify_all();
    }

    /// ¿Se puede instalar sola? No, si ya ha fallado varias veces con esta versión.
    pub fn may_install_alone(&self) -> bool {
        let i = self.shared.lock();
        let v = i.status.version.as_deref().unwrap_or_default();
        i.auto && i.status.phase == Phase::Ready && tries(&self.order.work, v) < MAX_TRIES
    }

    /// Entrega el cambio a otro proceso, que cerrará este. `window`: volver a abrir la ventana.
    pub fn install(&self, window: bool) -> Result<(), String> {
        let v = self.status().version.ok_or("no hay ninguna versión nueva")?;
        let o = &self.order;
        let go = || -> io::Result<()> {
            let n = tries(&o.work, &v) + 1;
            fs::write(o.work.join(TRIES), format!("{v} {n}"))?;
            let helper = o.work.join(HELPER);
            fs::copy(std::env::current_exe()?, &helper)?;
            let mut c = Command::new(helper);
            c.arg("update-apply").arg(&o.home).arg(if window { "window" } else { "tray" });
            c.current_dir(&o.work).creation_flags(CREATE_NO_WINDOW);
            c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop)
        };
        let r = go().map_err(|e| format!("no se ha podido empezar a actualizar: {e}"));
        let phase = if r.is_ok() { Phase::Installing } else { Phase::Failed };
        self.shared.set(phase, Some(v), r.as_ref().err().cloned());
        r
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
    }
}

/// ¿Está abierta la ventana del programa? Entonces no se actualiza sin preguntar.
pub fn window_open() -> bool {
    // SAFETY: nombre terminado en nulo.
    unsafe { !FindWindowW(wide("framelay-ventana").as_ptr(), std::ptr::null()).is_null() }
}

fn tries(work: &Path, version: &str) -> u32 {
    let t = fs::read_to_string(work.join(TRIES)).unwrap_or_default();
    t.split_once(' ').filter(|(v, _)| *v == version).and_then(|(_, n)| n.trim().parse().ok()).unwrap_or(0)
}

fn watch(s: &Shared, o: &Order) {
    let mut next = Instant::now() + FIRST;
    loop {
        let mut i = s.lock();
        loop {
            if i.stop {
                return;
            }
            let due = i.auto && Instant::now() >= next;
            // Mientras se instala no se toca la descarga.
            i.asked &= i.status.phase != Phase::Installing;
            if i.asked || due {
                break;
            }
            let wait = if i.auto { next.saturating_duration_since(Instant::now()) } else { EVERY };
            i = s.wake.wait_timeout(i, wait).unwrap_or_else(|e| e.into_inner()).0;
        }
        i.asked = false;
        drop(i);
        let r = look(s, o, &key());
        next = Instant::now() + if r.is_ok() { EVERY } else { AFTER_ERROR };
        if let Err(e) = r {
            s.set(Phase::Failed, None, Some(e));
        }
    }
}

/// Mira si hay algo nuevo y lo deja descargado y comprobado.
fn look(s: &Shared, o: &Order, key: &[u8; 64]) -> Result<(), String> {
    s.set(Phase::Checking, None, None);
    let base = format!("{}/latest/download", o.source);
    let text = net::get(&format!("{base}/{MANIFEST}"), 64 << 10)?;
    let signature = net::get(&format!("{base}/{SIGNATURE}"), 1 << 10)?;
    let r = Release::read(&text, &signature, key)?;
    if !r.newer_than(&o.now) {
        // Lo que quede es de una actualización ya hecha.
        let _ = fs::remove_dir_all(&o.work);
        s.set(Phase::UpToDate, None, None);
        return Ok(());
    }
    let kind = Kind::of(&o.home);
    let (file, item) = (o.work.join(kind.file()), r.item(kind));
    let there = || fs::File::open(&file).is_ok_and(|f| crypto::file_is(&f, item.size, &item.sha256));
    if !there() {
        s.set(Phase::Downloading, Some(r.version.clone()), None);
        let data = net::get(&format!("{}/download/v{}/{}", o.source, r.version, kind.file()), item.size)?;
        let save = |p: &Path, d: &[u8]| fs::write(p, d).map_err(|e| format!("no se ha podido guardar: {e}"));
        fs::create_dir_all(&o.work).map_err(|e| format!("no se ha podido guardar: {e}"))?;
        save(&file, &data)?;
    }
    if !there() {
        let _ = fs::remove_file(&file);
        return Err("la descarga no coincide con lo publicado".into());
    }
    let save = |n: &str, d: &[u8]| fs::write(o.work.join(n), d).map_err(|e| format!("no se ha podido guardar: {e}"));
    save(MANIFEST, &text)?;
    save(SIGNATURE, &signature)?;
    s.set(Phase::Ready, Some(r.version), None);
    Ok(())
}

/// Lo que hace la copia: comprueba otra vez, instala y vuelve a abrir Framelay, haya ido bien o mal.
pub fn apply(home: &Path, window: bool) -> Result<(), String> {
    let work = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_owned)).ok_or("sin carpeta")?;
    let r = change(home, &work, &key());
    if let Err(e) = &r {
        let _ = fs::write(work.join("error.txt"), e);
    }
    let mut c = Command::new(home.join("Framelay.exe"));
    if !window {
        c.arg("--background");
    }
    c.current_dir(home).creation_flags(CREATE_NO_WINDOW);
    let opened = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    r.and(opened.map(drop).map_err(|e| e.to_string()))
}

fn change(home: &Path, work: &Path, key: &[u8; 64]) -> Result<(), String> {
    let read = |n: &str| fs::read(work.join(n)).map_err(|e| e.to_string());
    let release = Release::read(&read(MANIFEST)?, &read(SIGNATURE)?, key)?;
    let kind = Kind::of(home);
    let (file, item) = (work.join(kind.file()), release.item(kind));
    // Abierto sin dejar escribir: lo que se comprueba es lo que se ejecuta.
    let held = fs::File::options().read(true).share_mode(SHARE_READ).open(&file).map_err(|e| e.to_string())?;
    if !crypto::file_is(&held, item.size, &item.sha256) {
        return Err("la descarga ha cambiado; no se instala".into());
    }
    match kind {
        Kind::Installed => {
            let mut c = Command::new(&file);
            c.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]).arg(format!("/DIR={}", home.display()));
            run(c).map_err(|e| format!("el instalador ha fallado: {e}"))
        }
        Kind::Portable => {
            let new = work.join("nueva");
            let _ = fs::remove_dir_all(&new);
            fs::create_dir_all(&new).map_err(|e| e.to_string())?;
            let mut c = tool("tar.exe");
            c.arg("-x").arg("-f").arg(&file).arg("-C").arg(&new);
            run(c).map_err(|e| format!("no se ha podido abrir el ZIP: {e}"))?;
            close(home)?;
            swap(&new.join("Framelay"), home).map_err(|e| format!("no se han podido cambiar los archivos: {e}"))
        }
    }
}

/// Lo mismo que «Cerrar todo», y espera a que los programas suelten sus archivos.
fn close(home: &Path) -> Result<(), String> {
    let mut c = Command::new(home.join("framelay-cli.exe"));
    c.args(["api", "quit"]).creation_flags(CREATE_NO_WINDOW);
    let _ = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    // En este orden: al cerrar la ventana aparece el icono junto al reloj.
    for class in ["framelay-ventana", "framelay-bandeja"] {
        let name = wide(class);
        for i in 0..30 {
            // SAFETY: nombre terminado en nulo; solo se pide a esa ventana que se cierre.
            unsafe {
                let h = FindWindowW(name.as_ptr(), std::ptr::null());
                if h.is_null() {
                    break;
                }
                if i == 0 {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let free = |n: &str| {
        let p = home.join(n);
        !p.exists() || fs::File::options().write(true).share_mode(0).open(p).is_ok()
    };
    for _ in 0..80 {
        if ["framelay-cli.exe", "framelay-overlay.exe", "Framelay.exe"].iter().all(|n| free(n)) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("Framelay sigue abierto".into())
}

fn files(at: &Path, under: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for f in fs::read_dir(at.join(under))? {
        let f = f?;
        let p = under.join(f.file_name());
        if f.file_type()?.is_dir() { files(at, &p, out)? } else { out.push(p) }
    }
    Ok(())
}

/// Cambia los archivos por los nuevos. Si uno falla, vuelve a poner los que había. Los que solo están
/// en la carpeta del usuario, como sus ajustes, no se tocan.
fn swap(new: &Path, home: &Path) -> io::Result<()> {
    let mut list = vec![];
    files(new, Path::new(""), &mut list)?;
    if !list.iter().any(|f| f == Path::new("Framelay.exe")) {
        return Err(io::Error::other("el ZIP no contiene Framelay"));
    }
    let old = |p: &Path| {
        let mut n = p.as_os_str().to_owned();
        n.push(".anterior");
        PathBuf::from(n)
    };
    let mut done: Vec<(PathBuf, bool)> = vec![];
    let mut all = || -> io::Result<()> {
        for f in &list {
            let to = home.join(f);
            if let Some(d) = to.parent() {
                fs::create_dir_all(d)?;
            }
            let had = to.exists();
            if had {
                let _ = fs::remove_file(old(&to));
                fs::rename(&to, old(&to))?;
            }
            done.push((to.clone(), had));
            fs::copy(new.join(f), &to)?;
        }
        Ok(())
    };
    let r = all();
    for (p, had) in done.iter().rev() {
        if r.is_err() {
            let _ = fs::remove_file(p);
            if *had {
                let _ = fs::rename(old(p), p);
            }
        } else if *had {
            let _ = fs::remove_file(old(p));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::test::sign;
    use std::io::{Read, Write};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("framelay-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn manifest(version: &str, data: &[u8]) -> Vec<u8> {
        let one = serde_json::json!({ "size": data.len(), "sha256": crypto::hex(&crypto::sha256(data).unwrap()) });
        serde_json::json!({ "version": version, "setup": one, "zip": one, "futuro": 1 }).to_string().into_bytes()
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(version("0.10.0") > version("0.9.12") && version("1.0.0") > version("0.99.99"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1.2.+3", "1.2.3/../x", " 1.2.3"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert!(KEY.len() == 128 && key() != [0; 64]);
    }

    #[test]
    fn only_what_the_author_signed_is_believed() {
        let text = manifest("0.2.0", b"x");
        let (key, sig) = sign(&text);
        let r = Release::read(&text, &sig, &key).unwrap();
        assert!(r.newer_than("0.1.9") && !r.newer_than("0.2.0") && !r.newer_than("0.3.0") && !r.newer_than("?"));
        assert!(Release::read(&manifest("9.0.0", b"x"), &sig, &key).is_err());
        assert!(Release::read(&text, &sig, &super::key()).is_err());
        let bad = manifest("1.0.0/..", b"x");
        let (key, sig) = sign(&bad);
        assert!(Release::read(&bad, &sig, &key).is_err());
    }

    /// Servidor de una descarga entera, con las mismas direcciones que GitHub.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for c in l.incoming() {
                let mut c = c.unwrap();
                let mut b = [0; 2048];
                let n = c.read(&mut b).unwrap_or(0);
                let path = String::from_utf8_lossy(&b[..n]).split(' ').nth(1).unwrap_or_default().to_owned();
                let (code, body) = files.iter().find(|f| f.0 == path).map_or((404, &[][..]), |f| (200, f.1.as_slice()));
                let _ = write!(c, "HTTP/1.1 {code} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = c.write_all(body);
            }
        });
        url
    }

    #[test]
    fn download_check_and_reject() {
        let d = folder("update");
        let look_at = |now: &str, publish: &[u8], serve_file: &[u8]| {
            let text = manifest("0.2.0", publish);
            let (key, sig) = sign(&text);
            let source = serve(vec![
                ("/latest/download/framelay.json", text),
                ("/latest/download/framelay.json.sig", sig),
                ("/download/v0.2.0/Framelay-Portable.zip", serve_file.to_vec()),
            ]);
            let s = Shared { inner: Mutex::default(), wake: Condvar::new() };
            let o = Order { source, work: d.join("obra"), home: d.clone(), now: now.into() };
            let r = look(&s, &o, &key);
            (r, s.lock().status.clone())
        };
        let (r, s) = look_at("0.1.0", b"nuevo", b"nuevo");
        assert_eq!((r, s.phase, s.version.as_deref()), (Ok(()), Phase::Ready, Some("0.2.0")));
        assert_eq!(fs::read(d.join("obra/Framelay-Portable.zip")).unwrap(), b"nuevo");
        assert!(look_at("0.1.0", b"nuevo", b"").0.is_ok(), "ya estaba descargada");
        let (r, _) = look_at("0.1.0", b"otro!", b"falso");
        assert!(r.unwrap_err().contains("no coincide") && !d.join("obra/Framelay-Portable.zip").exists());
        assert!(look_at("0.1.0", b"otro!", b"demasiado grande").0.unwrap_err().contains("más grande"));
        let (r, s) = look_at("0.2.0", b"nuevo", b"nuevo");
        assert_eq!((r, s.phase, d.join("obra").exists()), (Ok(()), Phase::UpToDate, false));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn it_gives_up_after_two_failures() {
        let d = folder("tries");
        assert_eq!(tries(&d, "0.2.0"), 0);
        fs::write(d.join(TRIES), "0.2.0 2").unwrap();
        assert_eq!((tries(&d, "0.2.0"), tries(&d, "0.3.0")), (2, 0));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn files_change_all_or_none() {
        let d = folder("swap");
        let (new, home) = (d.join("nueva"), d.join("casa"));
        for (p, t) in [
            (new.join("Framelay.exe"), "2"),
            (new.join("sensors/a.dll"), "2"),
            (new.join("z.txt"), "2"),
            (home.join("Framelay.exe"), "1"),
            (home.join("framelay.toml"), "mis ajustes"),
            (home.join("z.txt"), "1"),
        ] {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, t).unwrap();
        }
        let text = |p: &str| fs::read_to_string(home.join(p)).ok();
        let held = fs::File::options().read(true).share_mode(1).open(home.join("z.txt")).unwrap();
        assert!(swap(&new, &home).is_err(), "un archivo en uso");
        drop(held);
        assert_eq!((text("Framelay.exe"), text("z.txt")), (Some("1".into()), Some("1".into())));
        assert_eq!(text("sensors/a.dll"), None);
        swap(&new, &home).unwrap();
        assert_eq!((text("Framelay.exe"), text("sensors/a.dll")), (Some("2".into()), Some("2".into())));
        assert_eq!(text("framelay.toml").as_deref(), Some("mis ajustes"));
        assert!(!home.join("Framelay.exe.anterior").exists());
        fs::remove_file(new.join("Framelay.exe")).unwrap();
        assert!(swap(&new, &home).is_err(), "un ZIP que no es de Framelay");
        fs::remove_dir_all(d).unwrap();
    }
}
