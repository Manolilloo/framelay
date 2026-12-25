//! Lo que dice el motor, listo para dibujar. Sin nada de Windows.

use framelay_osd::{Advice, Advisor, Design, Feed, Row};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, time::Instant};

/// Lo que dice la configuración general. Un diseño con piezas trae su propio sitio y tamaño.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Options {
    pub position: String,
    /// Separación con los bordes.
    pub offset: [i32; 2],
    pub font_size: f32,
    pub scale: f32,
    pub opacity: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self { position: "top-left".into(), offset: [16, 16], font_size: 16.0, scale: 1.0, opacity: 0.85 }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct App {
    pub pid: u32,
    /// El indicio por el que se considera un juego, o nada.
    pub game: Option<Value>,
    pub foreground: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Page {
    metrics: Vec<String>,
    #[serde(default)]
    design: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct State {
    visible: bool,
    app: Option<App>,
    overlay: Options,
    presentation: u32,
    #[serde(default)]
    style: Value,
    page: Page,
    graphs: bool,
    graph_metrics: Vec<String>,
    /// Entre otras cosas, si Windows deja medir fotogramas.
    #[serde(default)]
    setup: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Visibility {
    status: String,
    advice: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Data {
    rows: Vec<Row>,
    graphs: Vec<Row>,
    visibility: Visibility,
}

/// Lo que se ve de los datos: mientras no cambie, no hay que volver a dibujar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    pub design: Design,
    pub offset: [i32; 2],
    rows: Vec<Row>,
    /// Valores anteriores de cada métrica con gráfica.
    trails: HashMap<String, Vec<f32>>,
    charts: bool,
    advice: Advice,
    /// El juego es dueño de su pantalla: consejo para el usuario.
    pub blocked: Option<String>,
}

impl Content {
    pub fn feed(&self) -> Feed<'_> {
        Feed {
            rows: &self.rows,
            trails: &self.trails,
            advice: self.advice,
            notice: self.blocked.as_deref(),
            editing: false,
            charts: self.charts,
        }
    }
}

/// Todo lo que hace falta para dibujar.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub visible: bool,
    pub app: Option<App>,
    pub presentation: u32,
    pub content: Content,
    advisor: Advisor,
    permit: String,
}

/// Lo que hay que pedir a `history` para una gráfica.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub chart: String,
    pub device: String,
    pub metric: String,
    pub window_ms: u32,
}

/// Los fotogramas llegan por bloques, con hasta 1,7 s de retraso.
const FRAMES_MS: u32 = 4000;
/// Lo que abarcan las demás gráficas.
const TRAIL_MS: u32 = 60_000;
/// Fotogramas que se conservan: caben de sobra en la gráfica más ancha.
const FRAMES: usize = 400;

impl Frame {
    /// El motor dice que se muestre un instante antes de mandar qué: aún saldría un recuadro vacío.
    pub fn is_empty(&self) -> bool {
        self.content.rows.is_empty() && self.content.blocked.is_none()
    }

    /// Qué historial hace falta: el de las métricas con gráfica que tienen lectura ahora.
    pub fn wants(&self) -> Vec<Ask> {
        let c = &self.content;
        let mut all: Vec<Ask> = vec![];
        for m in c.design.charts().filter(|_| self.visible && c.charts) {
            let row = c.rows.iter().find(|r| (r.request == m || r.metric() == m) && r.number().is_some());
            let Some(s) = row.and_then(|r| r.sensor.as_ref()).filter(|_| all.iter().all(|a| a.chart != m)) else {
                continue;
            };
            let frames = m == "Performance.Frametime";
            all.push(Ask {
                chart: m.into(),
                device: s.device.clone(),
                metric: if frames { "Performance.Frametime.Each".into() } else { s.metric.clone() },
                window_ms: if frames { FRAMES_MS } else { TRAIL_MS },
            });
        }
        all
    }

    /// Respuesta de `history`. Devuelve si ha cambiado.
    pub fn set_trail(&mut self, chart: &str, history: &Value) -> bool {
        let points = history["points"].as_array().map_or(&[][..], Vec::as_slice);
        let last = &points[points.len().saturating_sub(FRAMES)..];
        let new: Vec<f32> = last.iter().filter_map(|p| p[1].as_f64()).map(|v| v as f32).collect();
        let changed = self.content.trails.get(chart) != Some(&new);
        self.content.trails.insert(chart.into(), new);
        changed
    }

    /// Incorpora un aviso del motor. Devuelve si ha cambiado algo de lo que se ve.
    pub fn apply(&mut self, mut event: Value, now: Instant) -> Result<bool, String> {
        let before = self.clone();
        let c = &mut self.content;
        match event["event"].as_str() {
            Some("state") => {
                let s = State::deserialize(event["state"].take()).map_err(|e| e.to_string())?;
                let o = &s.overlay;
                let base = Design::base(&o.position, o.font_size * o.scale, o.opacity);
                let style = s.style["design"].as_str().unwrap_or_default();
                let graphs = if s.graphs { &s.graph_metrics[..] } else { &[] };
                c.design = Design::read(&s.page.design, &base)
                    .unwrap_or_else(|| Design::from_metrics(&s.page.metrics, graphs, style, &base));
                (c.offset, c.charts) = (o.offset, s.graphs);
                (self.visible, self.app, self.presentation) = (s.visible, s.app, s.presentation);
                self.permit = s.setup["fps"].as_str().unwrap_or_default().into();
            }
            Some("data") => {
                let d = Data::deserialize(event["data"].take()).map_err(|e| e.to_string())?;
                c.rows = d.rows;
                let more = d.graphs.into_iter().filter(|g| c.rows.iter().all(|r| r.request != g.request));
                let more: Vec<Row> = more.collect();
                c.rows.extend(more);
                c.blocked = (d.visibility.status == "blocked").then(|| d.visibility.advice.unwrap_or_default());
            }
            _ => {}
        }
        let advice = Advice::of(&self.content.rows).explain(&self.permit, self.app.is_some());
        self.advisor.update(advice, now);
        self.content.advice = self.advisor.now;
        // Sin lecturas no se conserva una gráfica vieja: parecería de ahora.
        let wanted = self.wants();
        self.content.trails.retain(|m, _| wanted.iter().any(|a| a.chart == *m));
        let same = (self.visible, &self.app, self.presentation, &self.content)
            == (before.visible, &before.app, before.presentation, &before.content);
        Ok(!same)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn put(f: &mut Frame, e: Value) -> Result<bool, String> {
        f.apply(e, Instant::now())
    }

    fn data(rows: Value, status: &str) -> Value {
        json!({ "event": "data", "data": { "rows": rows, "graphs": [], "visibility": { "status": status, "advice": "consejo" } } })
    }

    #[test]
    fn a_missing_reading_is_never_a_number() {
        let row = |mut s: Value| {
            if s.is_object() {
                (s["metric"], s["category"], s["device"]) = (json!("GPU.X"), json!("gpu"), json!("pci:1"));
            }
            json!({ "label": "GPU uso", "request": "x", "sensor": s })
        };
        let mut f = Frame::default();
        let rows = json!([
            row(json!({ "unit": "percent", "status": "valid", "value": 42.0 })),
            row(json!({ "unit": "percent", "status": "stale", "last": 41.0, "age_ms": 9 })),
            row(json!({ "unit": "percent", "status": "sensor_unavailable" })),
            row(json!({ "unit": "percent", "status": "not_supported" })),
            row(json!({ "unit": "percent", "status": "paused" })),
            row(Value::Null),
        ]);
        assert_eq!(put(&mut f, data(rows.clone(), "expected")), Ok(true));
        let got: Vec<_> = f.content.rows.iter().map(Row::text).collect();
        let want = [
            ("42 %", false),
            ("41 %", true),
            ("—", true),
            ("no compatible", true),
            ("…", true),
            ("no disponible", true),
        ];
        assert_eq!(got, want.map(|(t, dim)| (t.to_owned(), dim)));
        assert_eq!(put(&mut f, data(rows.clone(), "expected")), Ok(false), "sin cambios no se vuelve a dibujar");
        assert_eq!((put(&mut f, data(rows, "blocked")), f.content.blocked.as_deref()), (Ok(true), Some("consejo")));
    }

    #[test]
    fn state_and_unknown_messages() {
        let mut f = Frame::default();
        assert!(f.is_empty());
        let state = json!({ "event": "state", "state": {
            "visible": true, "profile": "x", "presentation": 2,
            "app": { "pid": 7, "exe": "j.exe", "game": "profile", "foreground": false },
            "page": { "name": "A", "index": 0, "count": 1, "metrics": ["GPU.Power"], "design": null }, "graphs": false, "graph_metrics": [],
            "overlay": { "position": "bottom-right", "offset": [1, 2], "font_size": 20.0, "scale": 1.5, "opacity": 0.5, "futuro": 1 },
            // El motor puede añadir campos sin que haya que cambiar el overlay.
            "style": { "design": "line", "color": "#fff" }, "futuro": { "x": [] },
        } });
        assert_eq!(put(&mut f, state), Ok(true));
        let d = &f.content.design;
        assert_eq!((d.strip, d.at, d.opacity, d.pieces.len()), (true, (1.0, 1.0), 50.0, 1));
        assert!(f.visible && f.is_empty(), "visible, pero sin nada que enseñar todavía");
        assert_eq!((f.content.offset, f.app.as_ref().unwrap().pid), ([1, 2], 7));
        assert_eq!(put(&mut f, json!({ "event": "algo nuevo" })), Ok(false));
        assert_eq!(f.content.advice, Advice::NoFrames, "hay un juego: no se dice que se espera uno");
        assert!(put(&mut f, json!({ "event": "state", "state": 3 })).is_err());
        assert!(f.visible, "un mensaje roto no cambia lo que había");
    }

    #[test]
    fn history_is_only_asked_for_what_is_drawn() {
        let row = |m: &str, v: Value| {
            let s = json!({ "metric": m, "category": "performance", "device": "app", "unit": "percent", "status": "valid", "value": v });
            json!({ "label": m, "request": m, "sensor": s })
        };
        let chart = |m: &str| json!({ "kind": "chart", "metric": m });
        let mut state = json!({ "event": "state", "state": {
            "visible": true, "presentation": 0, "app": null, "graphs": true, "graph_metrics": [],
            "overlay": { "position": "top", "offset": [0, 0], "font_size": 16.0, "scale": 1.0, "opacity": 0.5 },
            "page": { "metrics": ["GPU.Power"], "design": { "pieces": [
                chart("Performance.Frametime"), chart("GPU.Power"), chart("GPU.Power"), chart("CPU.Power.Package") ] } },
        } });
        let mut f = Frame::default();
        put(&mut f, state.clone()).unwrap();
        assert_eq!(f.wants(), []);
        let all = json!([row("Performance.Frametime", json!(16.0)), row("GPU.Power", json!(90.0))]);
        put(&mut f, data(all, "expected")).unwrap();
        let asks: Vec<_> = f.wants().into_iter().map(|a| (a.metric, a.window_ms)).collect();
        assert_eq!(asks, [("Performance.Frametime.Each".into(), FRAMES_MS), ("GPU.Power".into(), TRAIL_MS)]);
        let h = json!({ "points": [[20, 16.5], [3, 17.0]] });
        assert!(f.set_trail("GPU.Power", &h) && !f.set_trail("GPU.Power", &h));
        assert_eq!(f.content.trails["GPU.Power"], [16.5, 17.0]);
        // Al perder la lectura, la gráfica vieja no se queda en pantalla.
        put(&mut f, data(json!([]), "expected")).unwrap();
        assert!(f.content.trails.is_empty());
        state["state"]["graphs"] = json!(false);
        put(&mut f, state).unwrap();
        put(&mut f, data(json!([row("GPU.Power", json!(90.0))]), "expected")).unwrap();
        assert_eq!(f.wants(), []);
    }

    struct Fixed(framelay_runtime::State);

    impl framelay_runtime::Control for Fixed {
        fn state(&self) -> framelay_runtime::State {
            self.0.clone()
        }
        fn revision(&self) -> u64 {
            0
        }
        fn act(&self, _: framelay_hotkeys::Action) {}
        fn reload(&self) {}
        fn watch(&self, _: u64, _: Option<framelay_runtime::Watch>) {}
    }

    /// Los mensajes los escribe el motor de verdad: si cambia un nombre en un lado, falla aquí.
    #[test]
    fn it_understands_what_the_engine_really_sends() {
        use framelay_ipc::Handler;
        use framelay_metrics::Reading;
        use framelay_mock::{Behaviour, rigs};
        use framelay_runtime::{Controller, Event};
        use std::time::{Duration, Instant};

        let text = r#"
version = 1
[global]
pages = [{ name = "A", metrics = ["GPU.Usage.Total", "GPU.Temperature.HotSpot", "GPU.Nada", "CPU.Usage.Total"] }]
overlay = { position = "bottom-right", offset = [3, 4], font_size = 20.0, scale = 1.5, opacity = 0.5 }
graphs = { enabled = true, metrics = ["CPU.Usage.Total"] }
"#;
        let (gpu, cpu) = (rigs::gpu("nvidia", 1, 100), rigs::cpu("amd", 2, true));
        gpu.with(|s| s.value = 42.0);
        cpu.poll_as(Behaviour::Unavailable);
        let mut e = framelay_engine::Engine::new(Default::default(), vec![gpu.factory(), cpu.factory()]);
        e.start();
        let ready = |e: &framelay_engine::Engine| {
            let s = e.snapshot();
            s.iter().any(|s| s.reading.is_valid()) && s.iter().any(|s| s.reading == Reading::SensorUnavailable)
        };
        let end = Instant::now() + Duration::from_secs(5);
        while !ready(&e) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut c = Controller::new(framelay_config::Config::parse(text).unwrap());
        c.handle(Event::Action(framelay_hotkeys::Action::RestartPresentation));
        let state = framelay_runtime::State {
            revision: 1,
            view: c.view(),
            hotkeys: vec![],
            config_error: None,
            warnings: vec![],
        };
        let api = framelay_runtime::Api {
            overlay: Default::default(),
            setup: Default::default(),
            engine: std::sync::Arc::new(e),
            control: std::sync::Arc::new(Fixed(state)),
            report: Box::new(|| Value::Null),
            settings: framelay_runtime::Settings::new(Default::default()),
            quit: Default::default(),
        };
        let mut f = Frame::default();
        assert_eq!(put(&mut f, json!({ "event": "state", "state": api.state() })), Ok(true));
        let d = f.content.design.clone();
        assert_eq!((f.visible, f.content.offset, f.presentation, &f.app), (true, [3, 4], 1, &None));
        assert_eq!((d.at, d.size, d.opacity), ((1.0, 1.0), 215.0, 50.0));
        assert_eq!(put(&mut f, json!({ "event": "data", "data": api.data() })), Ok(true));
        let got: Vec<_> = f.content.rows.iter().map(Row::text).collect();
        let want = [("42 %", false), ("no compatible", true), ("no disponible", true), ("—", true)];
        assert_eq!(got, want.map(|(t, dim)| (t.to_owned(), dim)));
        let kinds: Vec<_> = d.pieces.iter().map(|p| (p.kind, p.metric.as_str())).collect();
        use framelay_osd::Kind::{Chart, Row as Line};
        let want =
            [(Line, "GPU.Usage.Total"), (Line, "GPU.Nada"), (Line, "CPU.Usage.Total"), (Chart, "CPU.Usage.Total")];
        assert_eq!(kinds, want);
        assert_eq!(f.content.blocked, None);
    }

    #[test]
    fn it_places_the_overlay_wherever_the_configuration_allows() {
        for p in ["top-left", "top", "top-right", "left", "right", "bottom-left", "bottom", "bottom-right"] {
            let c =
                framelay_config::Config::parse(&format!("version = 1\n[global]\noverlay = {{ position = \"{p}\" }}"));
            let sent = serde_json::to_value(&c.unwrap().effective(None).overlay).unwrap();
            let o = Options::deserialize(sent).unwrap();
            let at = Design::base(&o.position, 16.0, 1.0).at;
            let on = |a: &str, b: &str| {
                if p.contains(a) {
                    0.0
                } else if p.contains(b) {
                    1.0
                } else {
                    0.5
                }
            };
            assert_eq!(at, (on("left", "right"), on("top", "bottom")), "{p}");
        }
    }

    /// El motor solo mide lo que dice la página: si falta algo, el diseño saldría con rayas.
    #[test]
    fn the_first_configuration_measures_what_its_designs_show() {
        let e = framelay_config::Config::default().effective(None);
        for p in &e.pages {
            assert!(framelay_osd::PRESETS.iter().any(|x| x.1 == p.name), "«{}» no está en la galería", p.name);
            let v = serde_json::to_value(&p.design).unwrap();
            let d = Design::read(&v, &Design::default()).unwrap_or_else(|| panic!("«{}» no tiene diseño", p.name));
            assert_eq!(p.metrics, d.needs(), "{}", p.name);
        }
    }
}
