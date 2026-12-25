//! Datos de Windows para el informe y consumo del propio programa.

use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE, LPARAM, RECT, SYSTEMTIME},
    Graphics::Gdi::*,
    Security::*,
    System::{
        Diagnostics::ToolHelp::*,
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX},
        Registry::*,
        SystemInformation::GetSystemTime,
        Threading::*,
    },
};

/// Hora UTC: no revela la zona horaria.
pub fn utc_now() -> String {
    let mut t = SYSTEMTIME::default();
    // SAFETY: estructura local.
    unsafe { GetSystemTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Usage {
    /// Del total del equipo, desde la medición anterior.
    pub cpu_percent: f64,
    pub private_bytes: u64,
    pub resident_bytes: u64,
    pub handles: u32,
    pub threads: u32,
    /// Programas que ha abierto el motor: el overlay y PresentMon.
    pub children: Vec<ProcessUsage>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ProcessUsage {
    pub name: String,
    /// Falta la primera vez: no hay con qué comparar.
    pub cpu_percent: Option<f64>,
    pub private_bytes: u64,
}

/// Consumo de este proceso y de los que ha abierto, entre dos llamadas.
pub struct UsageMeter {
    at: Instant,
    cpu: Duration,
    /// Tiempo de CPU de cada hijo, por PID y hora de inicio.
    children: HashMap<(u32, u64), Duration>,
}

impl Default for UsageMeter {
    fn default() -> Self {
        // SAFETY: pseudoidentificador del proceso actual.
        let cpu = times(unsafe { GetCurrentProcess() }).1;
        let now = processes().1.iter().filter_map(child).map(|c| (c.key, c.cpu)).collect();
        Self { at: Instant::now(), cpu, children: now }
    }
}

/// Hora de inicio y tiempo de CPU.
fn times(p: HANDLE) -> (u64, Duration) {
    let mut t = [FILETIME::default(); 4];
    let [c, x, k, u] = &mut t;
    // SAFETY: estructuras locales; si el identificador no vale, quedan a cero.
    unsafe { GetProcessTimes(p, c, x, k, u) };
    let ticks = |f: &FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    (ticks(&t[0]), Duration::from_nanos((ticks(&t[2]) + ticks(&t[3])) * 100))
}

/// Memoria privada y residente.
fn memory(p: HANDLE) -> (u64, u64) {
    // SAFETY: estructura local con su tamaño; si el identificador no vale, queda a cero.
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        m.cb = size_of_val(&m) as u32;
        GetProcessMemoryInfo(p, (&raw mut m).cast::<PROCESS_MEMORY_COUNTERS>(), m.cb);
        (m.PrivateUsage as u64, m.WorkingSetSize as u64)
    }
}

/// Hilos de este proceso, y PID y nombre de los que ha abierto.
fn processes() -> (u32, Vec<(u32, String)>) {
    let (me, mut threads, mut children) = (std::process::id(), 0, vec![]);
    // SAFETY: instantánea propia, cerrada al final, y estructura con su tamaño declarado.
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return (0, children);
        }
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut more = Process32FirstW(h, &mut e);
        while more != 0 {
            if e.th32ProcessID == me {
                threads = e.cntThreads;
            } else if e.th32ParentProcessID == me {
                let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                children.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            }
            more = Process32NextW(h, &mut e);
        }
        CloseHandle(h);
    }
    (threads, children)
}

struct Child {
    key: (u32, u64),
    name: String,
    cpu: Duration,
    private: u64,
}

fn child((pid, name): &(u32, String)) -> Option<Child> {
    // SAFETY: identificador propio, cerrado al terminar; permiso mínimo de consulta.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, *pid);
        if h.is_null() {
            return None;
        }
        let ((start, cpu), (private, _)) = (times(h), memory(h));
        CloseHandle(h);
        // Windows reutiliza los PID: un proceso anterior a este no puede ser hijo suyo.
        let mine = start >= times(GetCurrentProcess()).0;
        mine.then(|| Child { key: (*pid, start), name: name.clone(), cpu, private })
    }
}

impl UsageMeter {
    pub fn read(&mut self) -> Usage {
        // SAFETY: pseudoidentificador del proceso actual.
        let p = unsafe { GetCurrentProcess() };
        let (now, cpu) = (Instant::now(), times(p).1);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let dt = (now - self.at).as_secs_f64();
        let percent = |now: Duration, before: Duration| {
            if dt > 0.0 { now.saturating_sub(before).as_secs_f64() / dt / cores * 100.0 } else { 0.0 }
        };
        let (threads, list) = processes();
        let found: Vec<Child> = list.iter().filter_map(child).collect();
        let children = found
            .iter()
            .map(|c| ProcessUsage {
                name: c.name.clone(),
                cpu_percent: self.children.get(&c.key).map(|b| percent(c.cpu, *b)),
                private_bytes: c.private,
            })
            .collect();
        let cpu_percent = percent(cpu, self.cpu);
        (self.at, self.cpu) = (now, cpu);
        self.children = found.into_iter().map(|c| (c.key, c.cpu)).collect();
        let (private_bytes, resident_bytes) = memory(p);
        let mut handles = 0;
        // SAFETY: variable local.
        unsafe { GetProcessHandleCount(p, &mut handles) };
        Usage { cpu_percent, private_bytes, resident_bytes, handles, threads, children }
    }
}

fn windows_text(name: &str) -> Option<String> {
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let (key, name) = (w(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), w(name));
    let (mut b, mut n) = ([0u16; 128], 256u32);
    // SAFETY: cadenas terminadas en nulo, y buffer y tamaño reales.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            b.as_mut_ptr().cast(),
            &mut n,
        )
    };
    (r == 0).then(|| String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
}

/// Pertenencia a un grupo integrado de Windows, tal como la ve este proceso.
fn in_group(rid: u32) -> Option<bool> {
    let nt = SID_IDENTIFIER_AUTHORITY { Value: [0, 0, 0, 0, 0, 5] };
    let (mut sid, mut yes) = (null_mut(), 0);
    // SAFETY: el SID se libera tras usarlo.
    unsafe {
        if AllocateAndInitializeSid(&nt, 2, 32, rid, 0, 0, 0, 0, 0, 0, &mut sid) == 0 {
            return None;
        }
        let ok = CheckTokenMembership(null_mut(), sid, &mut yes) != 0;
        FreeSid(sid);
        ok.then_some(yes != 0)
    }
}

unsafe extern "system" fn add_monitor(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> i32 {
    // SAFETY: `out` es el vector que pasa `monitors`, vivo durante la enumeración.
    unsafe {
        let out = &mut *(out as *mut Vec<Value>);
        let mut i: MONITORINFOEXW = std::mem::zeroed();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..std::mem::zeroed() };
        if GetMonitorInfoW(m, (&raw mut i).cast()) != 0
            && EnumDisplaySettingsW(i.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut d) != 0
        {
            let primary = i.monitorInfo.dwFlags & 1 != 0;
            out.push(json!({ "width": d.dmPelsWidth, "height": d.dmPelsHeight, "hz": d.dmDisplayFrequency, "primary": primary }));
        }
    }
    1
}

fn monitors() -> Vec<Value> {
    let mut v: Vec<Value> = vec![];
    // SAFETY: la función se ejecuta antes de volver, con `v` vivo.
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add_monitor), &raw mut v as LPARAM) };
    v
}

pub fn describe() -> Value {
    json!({
        "windows": windows_text("DisplayVersion"),
        "build": windows_text("CurrentBuildNumber"),
        "administrator": in_group(544),
        // Hace falta para medir fotogramas sin administrador.
        "performance_log_users": in_group(559),
        "monitors": monitors(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn children_are_measured() {
        let mut m = UsageMeter::default();
        let mut c =
            Command::new("cmd").args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let find = |u: Usage| u.children.into_iter().find(|c| c.name.eq_ignore_ascii_case("cmd.exe"));
        let first = find(m.read()).expect("se ve el proceso hijo");
        assert!(first.cpu_percent.is_none() && first.private_bytes > 0);
        let u = m.read();
        assert!(u.private_bytes > 0 && u.handles > 0 && u.threads > 0);
        assert!(find(u).unwrap().cpu_percent.is_some());
        let _ = c.kill();
        let _ = c.wait();
        assert!(find(m.read()).is_none());
    }
}
