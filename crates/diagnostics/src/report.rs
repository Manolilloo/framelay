//! Informe para comprobar otro equipo sin estar delante. Lo guarda el usuario y él decide si lo envía.

use crate::{Evidence, Redactor, Usage, diagnose, system};
use framelay_engine::Engine;
use framelay_metrics::{Category, DeviceId, Reading};
use framelay_runtime::{OverlayStatus, State, Visibility};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};

const WINDOW: Duration = Duration::from_secs(60);

pub fn report(
    e: &Engine,
    state: Option<&State>,
    visibility: &Visibility,
    overlay: Option<OverlayStatus>,
    usage: Usage,
    log: Vec<Value>,
) -> Value {
    let devices = e.devices();
    // El identificador de un disco es estable y sirve para reconocer el equipo: se numera.
    let mut alias = BTreeMap::<&DeviceId, String>::new();
    for c in [Category::Storage, Category::Network] {
        for (i, d) in devices.iter().filter(|d| d.category == c).enumerate() {
            alias.insert(&d.id, format!("{}:{}", if c == Category::Storage { "disk" } else { "net" }, i + 1));
        }
    }
    let chosen = e.snapshot();
    let mut values = BTreeMap::<_, BTreeMap<String, f64>>::new();
    let mut sensors = vec![];
    for s in e.all_sensors() {
        let d = &s.sensor.device;
        if let Some(v) = s.reading.as_number() {
            values.entry((d.0.clone(), s.sensor.metric.clone())).or_default().insert(s.provider.clone(), v);
        }
        let selected = chosen.iter().any(|c| {
            c.provider == s.provider && c.sensor.device == s.sensor.device && c.sensor.metric == s.sensor.metric
        });
        let minute = e.summary(&s.provider, &s.sensor.device, &s.sensor.metric, WINDOW);
        // El nombre de la aplicación medida solo aparece si es un juego.
        let hidden = s.sensor.metric == "Performance.Application" && !is_game(state);
        sensors.push(json!({
            "device": d,
            "metric": s.sensor.metric,
            "unit": s.sensor.unit,
            "provider": s.provider,
            "selected": selected,
            "period_ms": s.period_ms,
            "reading": if hidden && s.reading.is_valid() { Reading::text("<aplicación>") } else { s.reading },
            "last_minute": minute.map(|m| json!({ "count": m.count, "min": m.min, "max": m.max, "average": m.average })),
        }));
    }
    let agreement: Vec<_> = values
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|((d, m), v)| json!({ "device": d, "metric": m, "values": v }))
        .collect();
    let system = system::describe();
    let elevated = system["administrator"] == true;
    let may_trace = elevated || system["performance_log_users"] == true;
    let (providers, all) = (e.providers(), e.all_sensors());
    let findings = diagnose(&Evidence {
        providers: &providers,
        sensors: &all,
        state,
        visibility,
        overlay: overlay.as_ref(),
        may_trace,
        elevated,
        log: &log,
    });
    let state = state.map(|s| {
        let app = s.view.app.as_ref().map(|a| match a.game {
            Some(g) => json!({ "game": a.exe, "reason": g, "foreground": a.foreground }),
            None => json!("no es un juego"),
        });
        json!({
            "app": app,
            "visible": s.view.visible,
            "page_metrics": s.view.page.metrics,
            "graphs": s.view.graphs,
            "overlay_options": s.view.overlay,
            "hotkeys": s.hotkeys,
            "config_error": s.config_error,
            "warnings": s.warnings,
        })
    });
    let mut v = json!({
        "report": 1,
        "version": env!("CARGO_PKG_VERSION"),
        "created": system::utc_now(),
        "diagnosis": findings,
        "system": system,
        "devices": devices.iter().map(|d| json!({
            "id": d.id, "kind": d.category, "name": d.name, "vendor": d.vendor, "properties": d.properties,
        })).collect::<Vec<_>>(),
        "providers": providers,
        "sensors": sensors,
        "source_agreement": agreement,
        "overlay_visibility": visibility,
        "overlay": overlay,
        "state": state,
        "process": usage,
        "log": log,
    });
    Redactor::current().value(&mut v);
    replace_ids(&mut v, &alias);
    v
}

fn is_game(s: Option<&State>) -> bool {
    s.and_then(|s| s.view.app.as_ref()).is_some_and(|a| a.game.is_some())
}

fn replace_ids(v: &mut Value, alias: &BTreeMap<&DeviceId, String>) {
    match v {
        Value::String(s) => {
            // Solo o como parte de una métrica: `Storage.Temperature@disk:…`.
            let (head, id) = s.rsplit_once('@').map_or(("", s.as_str()), |(h, i)| (&s[..=h.len()], i));
            if let Some((_, a)) = alias.iter().find(|(d, _)| d.0 == id) {
                *s = format!("{head}{a}");
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| replace_ids(v, alias)),
        Value::Object(o) => o.values_mut().for_each(|v| replace_ids(v, alias)),
        _ => {}
    }
}
