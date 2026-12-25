use crate::{App, Key, Seen, System};
use std::{
    collections::HashSet,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    System::{
        Diagnostics::ToolHelp::*,
        Registry::*,
        Threading::{
            GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
    UI::{
        Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
        WindowsAndMessaging::*,
    },
};

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: identificador propio y válido.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn text(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

/// El permiso mínimo que existe: ni memoria, ni módulos, ni control del proceso.
fn open(pid: u32) -> Result<Owned, u32> {
    // SAFETY: sin punteros; el error se lee justo después.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { Err(GetLastError()) } else { Ok(Owned(h)) }
    }
}

fn started(h: &Owned) -> Option<u64> {
    let mut t = [FILETIME::default(); 4];
    let [c, e, k, u] = &mut t;
    // SAFETY: cuatro estructuras locales.
    let ok = unsafe { GetProcessTimes(h.0, c, e, k, u) } != 0;
    ok.then(|| (t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64)
}

fn path(h: &Owned) -> Option<String> {
    let mut b = vec![0u16; 32_768];
    let mut n = b.len() as u32;
    // SAFETY: buffer y tamaño reales.
    let ok = unsafe { QueryFullProcessImageNameW(h.0, 0, b.as_mut_ptr(), &mut n) } != 0;
    ok.then(|| String::from_utf16_lossy(&b[..n as usize]))
}

/// Nombre sin abrir el proceso, para los protegidos.
fn name_from_list(pid: u32) -> Option<String> {
    // SAFETY: instantánea propia y estructura con su tamaño declarado.
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let h = Owned(h);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut more = Process32FirstW(h.0, &mut e);
        while more != 0 {
            if e.th32ProcessID == pid {
                return Some(text(&e.szExeFile));
            }
            more = Process32NextW(h.0, &mut e);
        }
    }
    None
}

fn app(pid: u32) -> Option<App> {
    let h = open(pid).ok();
    let path = h.as_ref().and_then(path);
    let exe = match &path {
        Some(p) => p.rsplit('\\').next()?.to_owned(),
        None => name_from_list(pid)?,
    };
    Some(App { key: Key { pid, started: h.as_ref().and_then(started).unwrap_or(0) }, exe, path })
}

fn window_pid(w: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: si la ventana ya no existe, `pid` queda a cero.
    unsafe { GetWindowThreadProcessId(w, &mut pid) };
    pid
}

/// Las aplicaciones de la Tienda viven dentro de una ventana de otro proceso.
fn real_pid(w: HWND) -> u32 {
    let class = wide("Windows.UI.Core.CoreWindow");
    // SAFETY: cadena terminada en nulo; solo busca entre las ventanas hijas.
    let inner = unsafe { FindWindowExW(w, null_mut(), class.as_ptr(), null()) };
    match (window_pid(w), if inner.is_null() { 0 } else { window_pid(inner) }) {
        (outer, 0) => outer,
        (_, inner) => inner,
    }
}

fn fullscreen(w: HWND) -> bool {
    // SAFETY: estructuras locales con su tamaño declarado.
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let ok = GetWindowRect(w, &mut r) != 0
            && GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut m) != 0;
        let s = m.rcMonitor;
        let covers = r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom;
        ok && covers && GetWindowLongW(w, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION
    }
}

fn exclusive() -> bool {
    let mut s = 0;
    // SAFETY: entero local.
    unsafe { SHQueryUserNotificationState(&mut s) == S_OK && s == QUNS_RUNNING_D3D_FULL_SCREEN }
}

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: clave propia y abierta.
        unsafe { RegCloseKey(self.0) };
    }
}

/// Juegos que Windows ha registrado para este usuario (los usa Game Bar). Solo lectura.
/// No está documentado como API: si cambiara, quedan los demás indicios.
#[derive(Default)]
struct GameList {
    paths: HashSet<String>,
    stamp: u64,
    missed: String,
}

impl GameList {
    fn contains(&mut self, path: &str) -> bool {
        let p = path.to_lowercase();
        if self.paths.contains(&p) {
            return true;
        }
        let Some(k) = Self::open() else { return false };
        let stamp = Self::stamp(&k);
        // Un juego nuevo puede registrarse después de abrirse.
        if self.missed != p || self.stamp != stamp {
            self.paths = Self::load(&k);
            self.stamp = stamp;
            self.missed.clone_from(&p);
        }
        self.paths.contains(&p)
    }

    fn open() -> Option<RegKey> {
        let name = wide(r"System\GameConfigStore\Children");
        let mut k = null_mut();
        // SAFETY: cadena terminada en nulo y clave de salida local.
        let r = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, name.as_ptr(), 0, KEY_READ, &mut k) };
        (r == ERROR_SUCCESS).then_some(RegKey(k))
    }

    fn stamp(k: &RegKey) -> u64 {
        let mut t = FILETIME::default();
        // SAFETY: todos los datos que no interesan pueden ser nulos.
        unsafe {
            RegQueryInfoKeyW(
                k.0,
                null_mut(),
                null_mut(),
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut t,
            );
        }
        (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
    }

    fn load(k: &RegKey) -> HashSet<String> {
        let value = wide("MatchedExeFullPath");
        let (mut out, mut buf) = (HashSet::new(), vec![0u16; 4096]);
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut n = name.len() as u32;
            // SAFETY: buffers y tamaños reales; el nombre devuelto termina en nulo.
            let ok = unsafe {
                if RegEnumKeyExW(k.0, i, name.as_mut_ptr(), &mut n, null(), null_mut(), null_mut(), null_mut())
                    != ERROR_SUCCESS
                {
                    break;
                }
                let mut size = (buf.len() * 2) as u32;
                let out = buf.as_mut_ptr().cast();
                RegGetValueW(k.0, name.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, null_mut(), out, &mut size)
            };
            if ok == ERROR_SUCCESS {
                out.insert(text(&buf).to_lowercase());
            }
        }
        out
    }
}

/// El escritorio real.
#[derive(Default)]
pub struct Desktop {
    /// Última ventana consultada: solo se pregunta por el proceso cuando cambia.
    last: Option<(isize, u32, App)>,
    games: GameList,
}

impl Desktop {
    /// Una aplicación concreta, como si estuviera en primer plano y en ventana.
    pub fn describe(pid: u32) -> Option<Seen> {
        app(pid).map(|app| Seen { app, fullscreen: false, exclusive: false })
    }
}

impl System for Desktop {
    fn foreground(&mut self) -> Option<Seen> {
        // SAFETY: sin argumentos; puede no haber ventana.
        let w = unsafe { GetForegroundWindow() };
        if w.is_null() {
            return None;
        }
        let pid = real_pid(w);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let app = match &self.last {
            Some((lw, lp, a)) if (*lw, *lp) == (w as isize, pid) => a.clone(),
            _ => {
                let a = app(pid)?;
                self.last = Some((w as isize, pid, a.clone()));
                a
            }
        };
        Some(Seen { app, fullscreen: fullscreen(w), exclusive: exclusive() })
    }

    fn alive(&mut self, key: Key) -> bool {
        match open(key.pid) {
            Ok(h) => {
                let mut code = 0;
                // Un proceso terminado sigue siendo consultable mientras alguien lo tenga abierto.
                // SAFETY: entero local.
                let running = unsafe { GetExitCodeProcess(h.0, &mut code) } != 0 && code == STILL_ACTIVE as u32;
                running && (key.started == 0 || started(&h) == Some(key.started))
            }
            // Protegido, pero existe.
            Err(e) => e == ERROR_ACCESS_DENIED,
        }
    }

    fn listed_game(&mut self, path: &str) -> bool {
        self.games.contains(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_real_process_is_identified_until_it_exits() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut d = Desktop::default();
        let a = app(child.id()).unwrap();
        assert_eq!(a.exe.to_lowercase(), "ping.exe");
        assert_eq!(name_from_list(child.id()).unwrap().to_lowercase(), "ping.exe");
        assert!(a.key.started > 0 && d.alive(a.key));
        assert!(!d.alive(Key { started: a.key.started + 1, ..a.key }), "otro proceso con el mismo PID");
        child.kill().unwrap();
        child.wait().unwrap();
        // `child` conserva un identificador abierto, el caso más difícil.
        assert!(!d.alive(a.key));
    }

    #[test]
    fn unknown_programs_are_not_listed_as_games() {
        let mut d = Desktop::default();
        assert!(!d.listed_game(r"C:\Windows\System32\notepad.exe"));
        assert!(!d.listed_game(""));
    }
}
