//! Lo que se escribe en la consola. Es lo único de `framelay-cli run` que sobra cuando haya interfaz.

use crate::{Args, session::Session};
use framelay_engine::{Engine, SensorSnapshot};
use framelay_metrics::{Reading, format_value};
use framelay_runtime::{Visibility, resolve};

fn format_reading(s: &SensorSnapshot) -> String {
    match &s.reading {
        Reading::Valid { value } => format_value(value, s.sensor.unit),
        Reading::Stale { last, age_ms } => {
            format!("obsoleto: {} (hace {:.1} s)", format_value(last, s.sensor.unit), *age_ms as f64 / 1e3)
        }
        Reading::SensorUnavailable => "— sin dato ahora".into(),
        Reading::TemporaryFailure => "— fallo temporal".into(),
        Reading::DeviceDisconnected => "— desconectado".into(),
        Reading::ProviderNotStarted => "— esperando".into(),
        Reading::NotSupported => "— no compatible".into(),
        Reading::Paused => "— en pausa".into(),
    }
}

pub fn print_sensors(e: &Engine, a: &Args) {
    let names: std::collections::HashMap<_, _> = e.devices().into_iter().map(|d| (d.id, d.name)).collect();
    let mut device = None;
    let mut list = if a.all { e.all_sensors() } else { e.snapshot() };
    list.retain(|s| a.filter.is_empty() || s.sensor.metric.to_lowercase().contains(&a.filter));
    list.sort_by(|x, y| (x.sensor.category, &x.sensor.device).cmp(&(y.sensor.category, &y.sensor.device)));
    for s in list {
        if device.as_ref() != Some(&s.sensor.device) {
            println!("\n{}  [{}]", names.get(&s.sensor.device).map_or("?", |n| n), s.sensor.device.0);
            device = Some(s.sensor.device.clone());
        }
        println!("  {:<30} {:<38} {}", s.sensor.metric, format_reading(&s), s.provider);
    }
}

pub fn print_state(session: &Session) {
    let (e, s) = (session.engine(), &session.state());
    let v = &s.view;
    let app = v.app.as_ref().map_or("ninguna".into(), |a| {
        let kind = if a.game.is_some() { "juego" } else { "aplicación" };
        format!("{} ({kind}{})", a.exe, if a.foreground { "" } else { ", en segundo plano" })
    });
    println!("Aplicación: {app}");
    println!("Perfil: {}{}", v.profile, if v.manual_profile { " (elegido a mano)" } else { "" });
    let p = &v.page;
    println!("Página {}/{}: {}{}", p.index + 1, p.count, p.name, if v.visible { "" } else { "  [oculta]" });
    if let Visibility::Blocked { advice, .. } = session.visibility() {
        println!("AVISO: el overlay no podrá verse; {advice}");
    }
    if let Some(o) = session.overlay_status() {
        let shown = if o.shown { "a la vista" } else { "oculto" };
        println!("Overlay: {shown}, con {}", o.renderer);
        o.reason.iter().chain(&o.error).for_each(|r| println!("  {r}"));
    }
    if v.visible {
        println!();
        let graphs = if v.graphs { v.graph_metrics.as_slice() } else { &[] };
        for r in resolve(&[p.metrics.as_slice(), graphs].concat(), &e.snapshot(), &e.devices()) {
            match r.sensor {
                Some(s) => println!("  {:<44} {:<28} {}", r.label, format_reading(&s), s.sensor.device.0),
                None => println!("  {:<44} — este equipo no la tiene", r.request),
            }
        }
    }
    println!();
    for k in &s.hotkeys {
        let problem = k.problem.as_ref().map_or(String::new(), |p| format!("  AVISO: {p}"));
        println!("  {:<16} {}{problem}", k.chord, k.action.description());
    }
    session.notes().iter().chain(&s.warnings).for_each(|w| println!("  AVISO: {w}"));
    if let Some(m) = &s.config_error {
        println!("\n  ERROR en la configuración; sigue activa la anterior:\n  {m}");
    }
}
