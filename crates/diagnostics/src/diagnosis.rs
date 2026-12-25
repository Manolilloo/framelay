//! Convierte los datos en frases: qué no va bien, por qué y qué se puede hacer. Lógica pura.

use crate::Level;
use framelay_engine::{ProviderState, ProviderStatus, SensorSnapshot};
use framelay_metrics::{Category, Reading};
use framelay_runtime::{OverlayStatus, State, Visibility};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    /// `Info`: conviene saberlo, pero es normal o voluntario.
    pub level: Level,
    pub area: &'static str,
    pub what: String,
    pub advice: Option<String>,
}

/// Lo que se mira. `state` y `overlay` faltan si no hay un motor completo en marcha.
pub struct Evidence<'a> {
    pub providers: &'a [ProviderStatus],
    pub sensors: &'a [SensorSnapshot],
    pub state: Option<&'a State>,
    pub visibility: &'a Visibility,
    pub overlay: Option<&'a OverlayStatus>,
    /// Puede medir fotogramas: administrador o miembro del grupo que lo permite.
    pub may_trace: bool,
    /// El motor se ejecuta como administrador.
    pub elevated: bool,
    /// Líneas recientes del registro.
    pub log: &'a [Value],
}

/// Lo que cualquier equipo debería ofrecer.
const EXPECTED: [(Category, &str); 6] = [
    (Category::Performance, "FPS"),
    (Category::Gpu, "la tarjeta gráfica"),
    (Category::Cpu, "el procesador"),
    (Category::Memory, "la memoria"),
    (Category::Storage, "los discos"),
    (Category::Network, "la red"),
];

pub fn diagnose(e: &Evidence<'_>) -> Vec<Finding> {
    let mut out = vec![];
    let mut add = |level, area, what: String, advice: Option<&str>| {
        out.push(Finding { level, area, what, advice: advice.map(Into::into) })
    };
    let (warn, info) = (Level::Warn, Level::Info);
    if e.elevated {
        let advice =
            "ábrelo sin «Ejecutar como administrador»: así, un fallo o un programa malicioso harían menos daño";
        add(info, "permisos", "el motor se ejecuta como administrador y no lo necesita".into(), Some(advice));
    }
    let deciding = e.providers.iter().any(|p| matches!(p.state, ProviderState::NotStarted | ProviderState::Detecting));
    for (c, name) in EXPECTED {
        let any = e.sensors.iter().any(|s| s.sensor.category == c && s.reading != Reading::NotSupported);
        if !any && !deciding {
            let advice = (c == Category::Performance && !e.may_trace).then_some(
                "tu usuario no está en el grupo que puede medir fotogramas: pulsa «Activar FPS» en la ventana y vuelve a iniciar sesión",
            );
            add(warn, "sensores", format!("ninguna fuente da datos de {name}"), advice);
        }
    }
    for p in e.providers {
        match &p.state {
            // Puede necesitar permisos que el usuario no quiera dar: no es un fallo.
            ProviderState::Recovering(why) if p.optional.is_some() => {
                let gives = p.optional.map(|x| format!("es opcional; aporta {x}"));
                add(info, "fuente", format!("{} no se usa: {why}", p.id), gives.as_deref())
            }
            ProviderState::Recovering(why) | ProviderState::Degraded(why) => {
                add(warn, "fuente", format!("{} falla: {why}", p.id), Some("se reintenta sola"))
            }
            ProviderState::Disabled => add(
                info,
                "fuente",
                format!("{} está desactivada en la configuración", p.id),
                Some("para volver a usarla, quítala de «disabled_sources»"),
            ),
            ProviderState::Unresponsive => add(
                warn,
                "fuente",
                format!("{} no responde", p.id),
                Some("suele ser el driver del dispositivo: reinicia el equipo o actualízalo"),
            ),
            ProviderState::Active if p.failures > 0 => {
                let last = p.last_failure.as_deref().unwrap_or("sin detalle");
                add(
                    info,
                    "fuente",
                    format!("{} ha fallado {} veces y se ha recuperado; la última: {last}", p.id, p.failures),
                    None,
                )
            }
            _ => {}
        }
        if p.abandoned_threads > 0 {
            add(warn, "fuente", format!("{} tiene {} llamadas bloqueadas", p.id, p.abandoned_threads), None);
        }
    }
    for (event, level, what) in [
        ("panic", warn, "fallos internos del programa"),
        ("overlay_process", info, "cierres inesperados del overlay"),
        ("render_error", info, "errores de dibujo"),
        ("previous_session_unclean", info, "sesiones que no se cerraron bien"),
    ] {
        let n = e.log.iter().filter(|l| l["event"] == event).count();
        if n > 0 {
            add(level, "registro", format!("{what}: {n} en las últimas líneas"), None);
        }
    }
    let Some(s) = e.state else { return out };
    if let Some(m) = &s.config_error {
        add(warn, "configuración", m.clone(), Some("sigue activa la última versión correcta del archivo"));
    }
    s.warnings.iter().for_each(|w| add(warn, "configuración", w.clone(), None));
    for h in &s.hotkeys {
        if let Some(p) = &h.problem {
            let what = format!("{} ({}): {p}", h.chord, h.action.description());
            add(warn, "teclas", what, Some("elige otra combinación en el archivo de configuración"));
        }
    }
    if let Visibility::Blocked { advice, .. } = e.visibility {
        add(warn, "overlay", format!("no puede verse sobre el juego: {advice}"), None);
    }
    match e.overlay {
        None => add(info, "overlay", "no está abierto".into(), Some("se abre con «framelay-cli run --overlay»")),
        Some(o) => {
            if let Some(m) = &o.error {
                add(warn, "overlay", format!("no puede dibujar: {m}"), Some("se reintenta solo"));
            }
            if let (Some(r), false) = (&o.reason, o.shown) {
                add(info, "overlay", format!("no se ve: {r}"), None);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use framelay_metrics::{DeviceId, Unit};
    use framelay_runtime::Controller;
    use std::sync::Arc;

    fn provider(id: &str, state: ProviderState) -> ProviderStatus {
        ProviderStatus { id: id.into(), state, ..ProviderStatus::blank() }
    }

    fn sensors(but: Option<Category>) -> Vec<SensorSnapshot> {
        let all = EXPECTED.iter().map(|x| x.0).filter(|c| Some(*c) != but);
        let make = |c| SensorSnapshot {
            sensor: Arc::new(framelay_mock::sensor("A.B", c, Unit::None, &DeviceId::new("x"))),
            provider: "p".into(),
            reading: Reading::number(1.0),
            at_ms: None,
            period_ms: 1000,
        };
        all.map(make).collect()
    }

    fn state() -> State {
        let view = Controller::new(Default::default()).view();
        State { revision: 0, view, hotkeys: vec![], config_error: None, warnings: vec![] }
    }

    fn ask(p: &[ProviderStatus], x: &[SensorSnapshot], s: Option<&State>, o: Option<&OverlayStatus>) -> Vec<Finding> {
        let v = Visibility::Unknown;
        diagnose(&Evidence {
            providers: p,
            sensors: x,
            state: s,
            visibility: &v,
            overlay: o,
            may_trace: false,
            elevated: false,
            log: &[],
        })
    }

    #[test]
    fn a_healthy_computer_has_no_problems() {
        let p = [
            provider("a", ProviderState::Active),
            provider("b", ProviderState::NotCompatible("no hay ninguna GPU Intel".into())),
        ];
        let o = OverlayStatus { shown: true, ..Default::default() };
        assert_eq!(ask(&p, &sensors(None), Some(&state()), Some(&o)), []);
    }

    #[test]
    fn each_problem_is_named_and_the_optional_is_not_a_problem() {
        let mut helper = provider("auxiliar", ProviderState::Recovering("cerrado".into()));
        helper.optional = Some("temperatura");
        let mut shaky = provider("c", ProviderState::Active);
        (shaky.failures, shaky.last_failure) = (3, Some("driver ocupado".into()));
        let p = [helper, provider("b", ProviderState::Unresponsive), shaky, provider("d", ProviderState::Disabled)];
        let mut s = state();
        s.config_error = Some("línea 3".into());
        s.warnings.push("la fuente z no existe".into());
        let o = OverlayStatus { error: Some("sin memoria".into()), ..Default::default() };
        let f = ask(&p, &sensors(Some(Category::Performance)), Some(&s), Some(&o));
        let find = |t: &str| f.iter().find(|f| f.what.contains(t)).unwrap_or_else(|| panic!("{t}: {f:#?}"));
        assert_eq!(find("auxiliar").level, Level::Info);
        assert_eq!(find("d está desactivada").level, Level::Info);
        assert_eq!(find("b no responde").level, Level::Warn);
        assert!(find("c ha fallado 3").what.contains("driver ocupado"));
        assert!(find("FPS").advice.as_ref().unwrap().contains("grupo"));
        for t in ["línea 3", "fuente z", "sin memoria"] {
            assert_eq!(find(t).level, Level::Warn);
        }
        assert_eq!(f.len(), 8);
    }

    #[test]
    fn running_as_administrator_is_mentioned() {
        let v = Visibility::Unknown;
        let mut e = Evidence {
            providers: &[],
            sensors: &sensors(None),
            state: None,
            visibility: &v,
            overlay: None,
            may_trace: true,
            elevated: true,
            log: &[],
        };
        assert_eq!(diagnose(&e)[0].area, "permisos");
        e.elevated = false;
        assert_eq!(diagnose(&e), []);
    }

    #[test]
    fn nothing_is_missing_while_still_detecting() {
        assert_eq!(ask(&[provider("a", ProviderState::Detecting)], &[], None, None), []);
    }

    #[test]
    fn past_failures_come_from_the_log() {
        let v = Visibility::Unknown;
        let log = ["panic", "start", "panic"].map(|e| serde_json::json!({ "event": e }));
        let e = Evidence {
            providers: &[],
            sensors: &sensors(None),
            state: None,
            visibility: &v,
            overlay: None,
            may_trace: true,
            elevated: false,
            log: &log,
        };
        let f = diagnose(&e);
        assert_eq!((f.len(), f[0].level), (1, Level::Warn));
        assert!(f[0].what.ends_with("2 en las últimas líneas"));
    }
}
