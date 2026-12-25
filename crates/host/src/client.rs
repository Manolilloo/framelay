//! Órdenes que preguntan a un motor ya abierto, como hará la interfaz: solo a través de la API.

use crate::{Args, QUIT, wait};
use framelay_diagnostics::{Log, UsageMeter, report};
use framelay_engine::Engine;
use framelay_ipc::{Client, PIPE};
use framelay_runtime::visibility;
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn connect() -> Result<Client, String> {
    Client::connect(PIPE, TIMEOUT).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "el motor no está en marcha; ábrelo con «framelay-cli run»".into(),
        _ => format!("no se puede conectar con el motor: {e}"),
    })
}

/// Ejecutable del juego o la aplicación con perfil que ve el motor en marcha.
pub fn active_exe() -> Result<String, String> {
    let s = connect()?.request("state", Value::Null, TIMEOUT).map_err(|e| e.to_string())??;
    let none = "el motor no ve ningún juego abierto; indica el ejecutable: framelay-cli profiles add NOMBRE juego.exe";
    s["app"]["exe"].as_str().map(str::to_owned).ok_or(none.into())
}

/// Prueba la API desde fuera, como lo hará el overlay.
pub fn api(a: &Args) -> Result<(), String> {
    let lost = |e: std::io::Error| format!("se ha perdido la conexión: {e}");
    let (cmd, rest) =
        a.rest.split_first().ok_or("usa «framelay-cli api ORDEN [JSON]»; por ejemplo: framelay-cli api state")?;
    let args: Value = match rest {
        [] => Value::Null,
        [j] => serde_json::from_str(j).map_err(|e| format!("JSON no válido: {e}"))?,
        _ => return Err("sobran argumentos".into()),
    };
    let mut c = connect()?;
    println!("{}", c.request(cmd, args, TIMEOUT).map_err(lost)??);
    if cmd == "subscribe" {
        let end = a.seconds.map(|s| Instant::now() + Duration::from_secs(s));
        while !QUIT.load(Ordering::Relaxed) && end.is_none_or(|t| Instant::now() < t) {
            if let Some(v) = c.event(Duration::from_millis(100)).map_err(lost)? {
                println!("{v}");
            }
        }
    }
    Ok(())
}

/// El motor en marcha tiene más historia que contar; si no hay ninguno, se arranca uno un momento.
pub fn write_report(a: &Args, config: &Path, engine: impl FnOnce() -> Engine) -> Result<(), String> {
    let v = match connect() {
        Ok(mut c) => {
            println!("Preguntando al motor en marcha…");
            c.request("report", Value::Null, TIMEOUT).map_err(|e| e.to_string())??
        }
        Err(_) => {
            let s = a.seconds.unwrap_or(12);
            println!("Midiendo durante {s} s…");
            let (e, mut meter) = (engine(), UsageMeter::default());
            wait(s);
            let lines = Log::tail_of(&a.log_dir(config), crate::session::LOG_LINES);
            report(&e, None, &visibility(&e.snapshot()), None, meter.read(), lines)
        }
    };
    let path = a.output.clone().unwrap_or_else(|| "informe-framelay.json".into());
    std::fs::write(&path, format!("{v:#}\n")).map_err(|e| format!("no se puede guardar {}: {e}", path.display()))?;
    let n = |k: &str| v[k].as_array().map_or(0, Vec::len);
    let ok = |x: &&Value| x["state"] == json!("active");
    println!(
        "Guardado en {}\n{} dispositivos, {} sensores, {} de {} fuentes activas.",
        path.display(),
        n("devices"),
        n("sensors"),
        v["providers"].as_array().map_or(0, |p| p.iter().filter(ok).count()),
        n("providers")
    );
    let findings = v["diagnosis"].as_array().map_or(&[][..], Vec::as_slice);
    let (notes, problems): (Vec<_>, Vec<_>) = findings.iter().partition(|f| f["level"] == "info");
    println!("\n{}", if problems.is_empty() { "No se ha encontrado ningún problema." } else { "Problemas:" });
    let show = |f: &&Value| {
        println!("  [{}] {}", f["area"].as_str().unwrap_or_default(), f["what"].as_str().unwrap_or_default());
        f["advice"].as_str().iter().for_each(|a| println!("      {a}"));
    };
    problems.iter().for_each(show);
    if !notes.is_empty() {
        println!("Conviene saber:");
        notes.iter().for_each(show);
    }
    println!(
        "\nNo contiene tu nombre, el del equipo, números de serie ni otras aplicaciones. Revísalo antes de enviarlo."
    );
    Ok(())
}
