//! Lo que dice el motor, listo para dibujar. Sin nada de Windows.

use framelay_osd::{Board, Design, Row};
use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Options {
    pub position: Anchor,
    pub offset: [i32; 2],
    pub font_size: f32,
    pub scale: f32,
    pub opacity: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self { position: Anchor::TopLeft, offset: [16, 16], font_size: 16.0, scale: 1.0, opacity: 0.85 }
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
struct State {
    visible: bool,
    app: Option<App>,
    overlay: Options,
    presentation: u32,
    #[serde(default)]
    style: Value,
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

/// Todo lo que hace falta para dibujar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub visible: bool,
    pub app: Option<App>,
    pub options: Options,
    pub design: Design,
    pub presentation: u32,
    pub rows: Vec<Row>,
    /// Los últimos fotogramas, si se quiere su gráfica.
    pub frames: Vec<f32>,
    graph: bool,
    /// El juego es dueño de su pantalla: consejo para el usuario.
    pub blocked: Option<String>,
}

/// Fotogramas que se conservan: caben de sobra en la gráfica más ancha.
const FRAMES: usize = 400;

impl Frame {
    /// El motor dice que se muestre un instante antes de mandar qué: aún saldría un recuadro vacío.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.blocked.is_none()
    }

    pub fn board(&self) -> Board {
        let mut b = Board::new(&self.rows, self.design);
        b.frames = (self.graph && !self.frames.is_empty()).then(|| self.frames.clone());
        b.notice = self.blocked.clone();
        b
    }

    /// Dispositivo al que preguntar por los fotogramas, o nada si no hacen falta.
    pub fn wants_frames(&self) -> Option<&str> {
        let measured = |r: &&Row| r.metric().starts_with("Performance.") && r.number().is_some();
        let on = self.visible && self.graph && self.design == Design::Panel;
        on.then(|| self.rows.iter().find(measured)?.sensor.as_ref()).flatten().map(|s| s.device.as_str())
    }

    /// Respuesta de `history`. Devuelve si ha cambiado.
    pub fn set_frames(&mut self, history: &Value) -> bool {
        let points = history["points"].as_array().map_or(&[][..], Vec::as_slice);
        let last = &points[points.len().saturating_sub(FRAMES)..];
        let new: Vec<f32> = last.iter().filter_map(|p| p[1].as_f64()).map(|v| v as f32).collect();
        let changed = new != self.frames;
        self.frames = new;
        changed
    }

    /// Incorpora un aviso del motor. Devuelve si ha cambiado algo de lo que se ve.
    pub fn apply(&mut self, mut event: Value) -> Result<bool, String> {
        let before = self.clone();
        match event["event"].as_str() {
            Some("state") => {
                let s = State::deserialize(event["state"].take()).map_err(|e| e.to_string())?;
                (self.visible, self.app, self.options, self.presentation) =
                    (s.visible, s.app, s.overlay, s.presentation);
                self.design = Design::named(s.style["design"].as_str().unwrap_or_default());
            }
            Some("data") => {
                let d = Data::deserialize(event["data"].take()).map_err(|e| e.to_string())?;
                self.rows = d.rows;
                // La gráfica de frametime se dibuja; de las demás se enseña su valor.
                self.graph = d.graphs.iter().any(|r| r.metric().starts_with("Performance.Frametime"));
                let more = d.graphs.into_iter().filter(|r| !r.metric().starts_with("Performance.Frametime"));
                self.rows.extend(more);
                self.blocked = (d.visibility.status == "blocked").then(|| d.visibility.advice.unwrap_or_default());
            }
            _ => {}
        }
        if self.wants_frames().is_none() {
            self.frames.clear();
        }
        Ok(*self != before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        assert_eq!(f.apply(data(rows.clone(), "expected")), Ok(true));
        let got: Vec<_> = f.rows.iter().map(Row::text).collect();
        let want = [
            ("42 %", false),
            ("41 %", true),
            ("—", true),
            ("no compatible", true),
            ("…", true),
            ("no disponible", true),
        ];
        assert_eq!(got, want.map(|(t, dim)| (t.to_owned(), dim)));
        assert_eq!(f.apply(data(rows.clone(), "expected")), Ok(false), "sin cambios no se vuelve a dibujar");
        assert_eq!((f.apply(data(rows, "blocked")), f.blocked.as_deref()), (Ok(true), Some("consejo")));
    }

    #[test]
    fn state_and_unknown_messages() {
        let mut f = Frame::default();
        assert!(f.is_empty());
        let state = json!({ "event": "state", "state": {
            "visible": true, "profile": "x", "presentation": 2,
            "app": { "pid": 7, "exe": "j.exe", "game": "profile", "foreground": false },
            "overlay": { "position": "bottom-right", "offset": [1, 2], "font_size": 20.0, "scale": 1.5, "opacity": 0.5, "futuro": 1 },
            // El motor puede añadir campos sin que haya que cambiar el overlay.
            "style": { "design": "line", "color": "#fff" }, "futuro": { "x": [] },
        } });
        assert_eq!(f.apply(state), Ok(true));
        assert_eq!(f.design, Design::Line);
        assert!(f.visible && f.is_empty(), "visible, pero sin nada que enseñar todavía");
        assert_eq!((f.visible, f.options.position, f.app.as_ref().unwrap().pid), (true, Anchor::BottomRight, 7));
        assert_eq!(f.apply(json!({ "event": "algo nuevo" })), Ok(false));
        assert!(f.apply(json!({ "event": "state", "state": 3 })).is_err());
        assert!(f.visible, "un mensaje roto no cambia lo que había");
    }

    #[test]
    fn frames_are_only_asked_for_when_they_are_drawn() {
        let fps = json!({ "metric": "Performance.FPS", "category": "performance", "device": "app", "unit": "frames_per_second", "status": "valid", "value": 60.0 });
        let row = |m: &str| json!({ "label": m, "request": m, "sensor": fps });
        let mut f = Frame { visible: true, ..Default::default() };
        let mut e = data(json!([row("Performance.FPS")]), "expected");
        f.apply(e.clone()).unwrap();
        assert_eq!(f.wants_frames(), None);
        e["data"]["graphs"] = json!([{ "label": "x", "request": "Performance.Frametime", "sensor": null }]);
        f.apply(e.clone()).unwrap();
        assert_eq!((f.wants_frames(), f.rows.len(), f.board().frames), (Some("app"), 1, None));
        let h = json!({ "points": [[20, 16.5], [3, 17.0]] });
        assert!(f.set_frames(&h) && !f.set_frames(&h));
        assert_eq!(f.board().frames, Some(vec![16.5, 17.0]));
        f.design = Design::Fps;
        assert_eq!(f.wants_frames(), None);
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
            engine: std::sync::Arc::new(e),
            control: std::sync::Arc::new(Fixed(state)),
            report: Box::new(|| Value::Null),
            settings: framelay_runtime::Settings::new(Default::default()),
            quit: Default::default(),
        };
        let mut f = Frame::default();
        assert_eq!(f.apply(json!({ "event": "state", "state": api.state() })), Ok(true));
        let o = Options { position: Anchor::BottomRight, offset: [3, 4], font_size: 20.0, scale: 1.5, opacity: 0.5 };
        assert_eq!((f.visible, f.options, f.presentation, &f.app), (true, o, 1, &None));
        assert_eq!(f.apply(json!({ "event": "data", "data": api.data() })), Ok(true));
        let got: Vec<_> = f.rows.iter().map(Row::text).collect();
        let absent = ("—", true);
        let want = [("42 %", false), ("no compatible", true), ("no disponible", true), absent, absent];
        assert_eq!(got, want.map(|(t, dim)| (t.to_owned(), dim)));
        let b = f.board();
        assert_eq!((b.lines[0].label.as_str(), b.lines[0].bar, b.frames), ("GPU", Some(0.42), None));
        assert_eq!(f.blocked, None);
    }

    #[test]
    fn it_places_the_overlay_wherever_the_configuration_allows() {
        for p in ["top-left", "top", "top-right", "left", "right", "bottom-left", "bottom", "bottom-right"] {
            let c =
                framelay_config::Config::parse(&format!("version = 1\n[global]\noverlay = {{ position = \"{p}\" }}"));
            let sent = serde_json::to_value(&c.unwrap().effective(None).overlay).unwrap();
            assert_eq!(sent["position"], p);
            Options::deserialize(sent).unwrap();
        }
    }
}
