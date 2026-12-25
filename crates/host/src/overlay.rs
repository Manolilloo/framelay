//! Mantiene abierto el programa que dibuja. Va en un proceso aparte: si falla, se vuelve a abrir
//! sin que el motor lo note.

use std::{
    io,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// Código con el que avisa de que ya hay otro overlay abierto.
const ALREADY_OPEN: i32 = 3;
/// Si dura menos que esto, el siguiente intento espera más.
const STABLE: Duration = Duration::from_secs(60);
const MAX_WAIT: Duration = Duration::from_secs(60);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct OverlayProcess {
    exe: PathBuf,
    args: Vec<String>,
    child: Option<(Child, Instant)>,
    retry: Option<Instant>,
    failures: u32,
}

/// Espera antes de reabrirlo tras `failures` cierres seguidos.
fn delay(failures: u32) -> Duration {
    Duration::from_secs(1 << failures.min(6)).min(MAX_WAIT)
}

impl OverlayProcess {
    pub fn new(renderer: Option<&str>, follow: Option<u32>) -> io::Result<Self> {
        let exe = std::env::current_exe()?.with_file_name("framelay-overlay.exe");
        if !exe.is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "falta framelay-overlay.exe junto a framelay-cli.exe"));
        }
        let mut args = vec!["--parent".into(), std::process::id().to_string()];
        if let Some(r) = renderer {
            args.extend(["--renderer".into(), r.into()]);
        }
        if let Some(p) = follow {
            args.extend(["--follow".into(), p.to_string()]);
        }
        Ok(Self { exe, args, child: None, retry: None, failures: 0 })
    }

    /// Se llama a menudo. Devuelve un problema nuevo, si lo hay.
    pub fn check(&mut self) -> Option<String> {
        if let Some((c, since)) = &mut self.child {
            let code = match c.try_wait() {
                Ok(None) => return None,
                Ok(Some(s)) => s.code().unwrap_or(-1),
                Err(_) => -1,
            };
            self.failures = if since.elapsed() >= STABLE { 1 } else { self.failures + 1 };
            self.child = None;
            self.retry = Some(Instant::now() + delay(self.failures));
            return Some(if code == ALREADY_OPEN {
                "ya hay otro overlay abierto".into()
            } else {
                format!("el overlay se ha cerrado (código {code:#x}); se volverá a abrir")
            });
        }
        if self.retry.is_some_and(|t| Instant::now() < t) {
            return None;
        }
        let mut c = Command::new(&self.exe);
        c.args(&self.args).creation_flags(CREATE_NO_WINDOW);
        match c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(c) => {
                self.child = Some((c, Instant::now()));
                None
            }
            Err(e) => {
                self.failures += 1;
                self.retry = Some(Instant::now() + delay(self.failures));
                Some(format!("no se puede abrir el overlay: {e}"))
            }
        }
    }
}

impl Drop for OverlayProcess {
    fn drop(&mut self) {
        if let Some((c, _)) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_after_each_failure() {
        let s: Vec<_> = (1..9).map(|n| delay(n).as_secs()).collect();
        assert_eq!(s, [2, 4, 8, 16, 32, 60, 60, 60]);
    }
}
