//! `framelay-cli run`: el motor completo, con la consola como única pantalla.

use crate::{Args, QUIT, console::print_state, session::*};
use framelay_engine::Engine;
use framelay_providers::Target;
use framelay_setup::Order;
use std::{
    path::PathBuf,
    process::ExitCode,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

pub fn run(e: Engine, a: &Args, config: PathBuf, target: Target) -> ExitCode {
    let logs = (!a.no_logs).then(|| a.log_dir(&config));
    // Al lado de la configuración: la carpeta del programa puede no dejar escribir.
    let home = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from));
    let updates = a.updates.clone().zip(home).map(|(source, home)| Order {
        source,
        work: config.with_file_name("actualizacion"),
        home,
        now: env!("CARGO_PKG_VERSION").into(),
    });
    let o = Options { updates, config, logs, follow: a.pid, overlay: a.overlay, renderer: a.renderer.clone() };
    let mut s = match Session::start(e, target, o) {
        Ok(s) => s,
        Err(m) => {
            eprintln!("no se pudo iniciar: {m}");
            return 1.into();
        }
    };
    let end = a.seconds.map(|s| Instant::now() + Duration::from_secs(s));
    let (mut seen, mut drawn) = (None, None::<Instant>);
    while !QUIT.load(Ordering::Relaxed) && !s.asked_to_quit() && end.is_none_or(|t| Instant::now() < t) {
        s.tick();
        let changed = seen != Some(s.revision());
        let redraw = !a.json && drawn.is_none_or(|t| t.elapsed() >= Duration::from_secs(1));
        if !a.quiet && (changed || redraw) {
            seen = Some(s.revision());
            drawn = Some(Instant::now());
            if a.json {
                println!("{}", serde_json::to_value(s.state()).unwrap_or_default());
            } else {
                print!("\x1b[2J\x1b[H");
                print_state(&s);
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    s.stop();
    0.into()
}
