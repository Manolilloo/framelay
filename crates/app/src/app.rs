//! Estado de la ventana y qué hace cada control. No sabe nada de mensajes de Windows.

use crate::{
    canvas::*,
    config::*,
    data::*,
    link::{Engine, Inbox, Link, Reply, Wish},
    scene::Scene,
    ui::*,
};
use framelay_osd::Row;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

const TOAST: Duration = Duration::from_secs(5);

/// Lo que solo puede hacer la ventana.
#[derive(Debug, PartialEq)]
pub enum Ask {
    Nothing,
    ChooseGame,
    Close,
}

/// Métricas que se ofrecen para el overlay, por componente. Las demás se pueden escribir en el archivo.
pub const OFFER: [(&str, &[(&str, &str)]); 6] = [
    (
        "Juego",
        &[
            ("Performance.FPS", "FPS"),
            ("Performance.FPS.Low1", "1 % low"),
            ("Performance.FPS.Low01", "0,1 % low"),
            ("Performance.FPS.Average", "Media"),
            ("Performance.Frametime", "Frametime"),
        ],
    ),
    (
        "Gráfica",
        &[
            ("GPU.Usage.Total", "Uso"),
            ("GPU.Temperature.Core", "Temperatura"),
            ("GPU.Temperature.HotSpot", "Punto caliente"),
            ("GPU.Power", "Consumo"),
            ("GPU.Clock.Core", "Reloj"),
            ("GPU.Memory.Used", "VRAM"),
            ("GPU.Fan.0.Speed", "Ventilador"),
        ],
    ),
    (
        "Procesador",
        &[
            ("CPU.Usage.Total", "Uso"),
            ("CPU.Temperature.Package", "Temperatura"),
            ("CPU.Power.Package", "Consumo"),
            ("CPU.Clock.Active", "Reloj"),
        ],
    ),
    ("Memoria", &[("Memory.Usage", "Uso"), ("Memory.Used", "GB en uso")]),
    ("Red", &[("Network.Download", "Bajada"), ("Network.Upload", "Subida")]),
    ("Discos", &[("Storage.Temperature@*", "Temperatura"), ("Storage.Activity@*", "Actividad")]),
];

/// El orden en que se añaden: el mismo en que se ofrecen.
pub fn known() -> Vec<&'static str> {
    OFFER.iter().flat_map(|g| g.1.iter().map(|m| m.0)).collect()
}

/// Preparación para cambiar el aspecto de un perfil.
pub struct Editor {
    pub scope: String,
    pub tab: usize,
    pub sky: usize,
    /// Rectángulo de la escena y del overlay dibujado, para arrastrarlo.
    pub scene: Rect,
    pub osd: Rect,
    /// Esquina mientras se arrastra, y por dónde se cogió.
    pub drag: Option<((f32, f32), (f32, f32))>,
}

pub struct App {
    pub link: Arc<Link>,
    pub page: Page,
    pub engine: Engine,
    pub state: Value,
    pub config: Config,
    pub devices: Value,
    pub providers: Value,
    /// Métricas que alguna fuente de este equipo sabe medir.
    pub possible: Option<Vec<String>>,
    pub rows: Vec<Row>,
    pub series: Vec<Series>,
    pub frames: Frames,
    pub hero: usize,
    /// Máximo de la gráfica grande. Se acerca poco a poco para que la curva no dé saltos.
    pub top: f32,
    /// Segundos hacia atrás que se están mirando.
    pub back: Option<f64>,
    pub editor: Editor,
    pub scenery: Scene,
    /// Valor de una barra mientras se mueve.
    pub sliding: Option<(Slider, f64)>,
    /// Acción cuya tecla se está eligiendo.
    pub capture: Option<String>,
    pub confirm: Option<Act>,
    pub toast: Option<(String, Instant)>,
    pub scroll: f32,
    /// Lo que sobra por debajo de la parte visible.
    pub overflow: f32,
    pub hits: Vec<Hit>,
    pub timeline: Rect,
    pub hidden: bool,
    /// Informe recibido, a la espera de que se elija dónde guardarlo.
    pub report: Option<String>,
    asked: bool,
    /// Cuándo se preguntó por última vez qué hardware hay.
    listed: f64,
    start: Instant,
}

impl App {
    pub fn new(link: Arc<Link>) -> Self {
        let a = Self {
            link,
            page: Page::Home,
            engine: Engine::Connecting,
            state: Value::Null,
            config: Config::default(),
            devices: Value::Null,
            providers: Value::Null,
            possible: None,
            rows: vec![],
            series: HOME.iter().map(|_| Series::default()).collect(),
            frames: Frames::default(),
            hero: FPS,
            top: 0.0,
            back: None,
            editor: Editor {
                scope: GLOBAL.into(),
                tab: 0,
                sky: 0,
                scene: Rect::default(),
                osd: Rect::default(),
                drag: None,
            },
            scenery: Scene::default(),
            sliding: None,
            capture: None,
            confirm: None,
            toast: None,
            scroll: 0.0,
            overflow: 0.0,
            hits: vec![],
            timeline: Rect::default(),
            hidden: false,
            report: None,
            asked: false,
            listed: 0.0,
            start: Instant::now(),
        };
        a.wish();
        a
    }

    pub fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Dice al motor qué hace falta para lo que se ve, y nada más.
    pub fn wish(&self) {
        let metrics = match (self.hidden, self.page) {
            (false, Page::Home) => HOME.iter().chain(&DISKS).map(|m| m.to_string()).collect(),
            (false, Page::Overlay) => self.tab_metrics(),
            _ => vec![],
        };
        self.link.wish(Wish { metrics, history: !self.hidden && self.page == Page::Home });
    }

    pub fn hide(&mut self, yes: bool) {
        if self.hidden != yes {
            self.hidden = yes;
            self.wish();
        }
    }

    /// Incorpora lo que haya llegado del motor.
    pub fn receive(&mut self) {
        let i: Inbox = self.link.take();
        if let Some(e) = i.engine {
            if e != Engine::On {
                (self.state, self.rows, self.asked) = (Value::Null, vec![], false);
                self.providers = Value::Null;
            }
            self.engine = e;
        }
        if let Some(d) = i.devices {
            self.devices = d;
        }
        if let Some(s) = i.state {
            self.state = s;
        }
        if let Some(c) = i.config {
            self.configure(c);
        }
        let now = self.now();
        if !i.past.is_empty() {
            // Se ha dejado de mirar un rato: lo que hay en medio lo sabe el motor.
            self.series = HOME.iter().map(|_| Series::default()).collect();
            self.frames = Frames::default();
            i.past.iter().for_each(|(n, h)| self.series[*n].seed(now, h));
        }
        if let Some(h) = i.frames {
            self.frames.add(now, &h);
        }
        if let Some((wish, rows)) = i.rows {
            if wish.history {
                for (n, m) in HOME.iter().enumerate() {
                    let v = row(&rows, m).and_then(Row::number);
                    self.series[n].push(now, v.map_or(f32::NAN, |v| v as f32));
                }
            }
            self.rows = rows;
            // Las fuentes tardan un momento en decir qué hardware hay, y puede cambiar.
            let named = |id: &str| self.devices.as_array().is_some_and(|d| d.iter().any(|d| d["id"] == id));
            let sensors = self.rows.iter().filter(|r| !r.metric().starts_with("Performance."));
            if now - self.listed > 2.0 && sensors.filter_map(|r| r.sensor.as_ref()).any(|s| !named(&s.device)) {
                self.listed = now;
                self.link.ask("devices", json!({}));
            }
        }
        for r in i.replies {
            self.reply(r);
        }
        if self.engine == Engine::On && !self.asked && matches!(self.page, Page::Overlay | Page::Settings) {
            self.asked = true;
            self.link.ask("providers", json!({}));
            self.link.ask("sensors", json!({ "all": true }));
        }
    }

    fn configure(&mut self, c: Value) {
        self.config = Config(c);
        if self.config.profile(&self.editor.scope).is_none() {
            self.editor.scope = GLOBAL.into();
        }
        self.editor.tab = self.editor.tab.min(self.config.pages(&self.editor.scope).len().saturating_sub(1));
        self.wish();
    }

    /// El archivo se puede cambiar a mano o con `framelay-cli`: al volver a mirar se lee otra vez.
    pub fn refresh(&self) {
        if self.engine == Engine::On && self.page != Page::Home {
            self.link.ask("config", json!({}));
        }
    }

    fn reply(&mut self, r: Reply) {
        match (r.cmd, r.result) {
            // En general no hace falta decir que es «Global».
            (_, Err(e)) => self.say(e.strip_prefix("«Global»: ").unwrap_or(&e)),
            ("config", Ok(v)) => self.configure(v),
            ("providers", Ok(v)) => self.providers = v,
            ("devices", Ok(v)) => self.devices = v,
            ("sensors", Ok(v)) => {
                let able = v.as_array().into_iter().flatten().filter(|s| s["status"] != "not_supported");
                self.possible = Some(able.filter_map(|s| s["metric"].as_str().map(str::to_owned)).collect());
            }
            ("report", Ok(v)) => self.report = Some(serde_json::to_string_pretty(&v).unwrap_or_default()),
            _ => {}
        }
    }

    pub fn say(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    /// Mide el tiempo que queda de aviso, o lo quita.
    pub fn toast_left(&mut self) -> Option<Duration> {
        let left = TOAST.saturating_sub(self.toast.as_ref()?.1.elapsed());
        if left.is_zero() {
            self.toast = None;
        }
        Some(left)
    }

    pub fn game(&self) -> Option<&str> {
        self.state["app"]["exe"].as_str()
    }

    /// ¿Hay cifras de FPS en este momento?
    pub fn playing(&self) -> bool {
        row(&self.rows, HOME[FPS]).is_some_and(|r| r.number().is_some())
    }

    pub fn profile(&self) -> &str {
        self.state["profile"].as_str().unwrap_or(GLOBAL)
    }

    fn tab_metrics(&self) -> Vec<String> {
        self.config.pages(&self.editor.scope).into_iter().nth(self.editor.tab).map_or(vec![], |p| p.1)
    }

    pub fn edit(&mut self, key: &str, v: Value) {
        self.edit_in(&self.editor.scope.clone(), key, v);
    }

    fn edit_in(&mut self, profile: &str, key: &str, v: Value) {
        if self.engine != Engine::On {
            return self.say("El motor no está abierto: no se puede guardar");
        }
        self.config.set(profile, key, &v);
        let e = json!({ "op": "set", "profile": profile, "key": key, "value": v });
        self.link.ask("edit", json!({ "edits": [e] }));
    }

    fn edit_pages(&mut self, change: impl FnOnce(&mut Vec<(String, Vec<String>)>)) {
        let mut p = self.config.pages(&self.editor.scope);
        change(&mut p);
        self.edit("pages", pages_value(&p));
        self.wish();
    }

    /// Opciones de aspecto que un perfil tiene distintas de las generales.
    pub fn own_look(&self) -> Vec<&'static str> {
        let keys = [
            "pages",
            "style.design",
            "graphs.enabled",
            "overlay.position",
            "overlay.offset",
            "overlay.scale",
            "overlay.font_size",
            "overlay.opacity",
        ];
        let own = |k: &&str| self.editor.scope != GLOBAL && self.config.own(&self.editor.scope, k);
        keys.into_iter().filter(own).collect()
    }

    pub fn create(&mut self, exe: &str) {
        if self.engine != Engine::On {
            return self.say("El motor no está abierto: no se puede guardar");
        }
        let name = stem(exe).to_owned();
        self.link.ask("edit", json!({ "edits": [{ "op": "add", "profile": name, "exe": exe }] }));
    }

    pub fn act(&mut self, a: Act) -> Ask {
        // Borrar y cerrar piden una segunda pulsación. Cualquier otra cosa lo cancela.
        let sure = self.confirm.take().as_ref() == Some(&a);
        self.capture = None;
        match a {
            Act::Go(p) => {
                if self.page != p {
                    (self.page, self.scroll, self.back) = (p, 0.0, None);
                    self.asked = false;
                    if p != Page::Overlay {
                        self.scenery.release();
                    }
                    self.rows.clear();
                    self.wish();
                    self.refresh();
                    self.receive();
                }
            }
            Act::ToggleOverlay => self.link.ask("action", json!({ "action": "toggle_overlay" })),
            Act::Hero(i) => {
                self.hero = if self.hero == i { FPS } else { i };
                self.top = 0.0;
            }
            Act::Scope(s) => {
                (self.editor.scope, self.editor.tab) = (s, 0);
                self.wish();
            }
            Act::Tab(i) => {
                self.editor.tab = i;
                self.wish();
            }
            Act::AddTab => {
                let n = self.config.pages(&self.editor.scope).len();
                self.edit_pages(|p| p.push((format!("Página {}", n + 1), vec!["Performance.FPS".into()])));
                self.editor.tab = n;
                self.wish();
            }
            Act::RemoveTab => {
                let i = self.editor.tab;
                self.editor.tab = i.saturating_sub(1);
                self.edit_pages(|p| drop(p.remove(i)));
            }
            Act::Metric(m) => {
                let i = self.editor.tab;
                if self.tab_metrics() == [m] {
                    self.say("Tiene que quedar al menos un dato. Para no ver nada, oculta el overlay");
                } else {
                    self.edit_pages(|p| p.get_mut(i).into_iter().for_each(|p| toggle(&mut p.1, m, &known())));
                }
            }
            Act::Design(d) => self.edit("style.design", json!(d)),
            Act::Frames => {
                let on = self.config.get(&self.editor.scope, "graphs.enabled") == &json!(true);
                self.edit("graphs.enabled", json!(!on));
            }
            Act::Anchor(p) => self.edit("overlay.position", json!(p)),
            Act::Sky(i) => self.editor.sky = i,
            Act::Inherit => {
                let scope = &self.editor.scope;
                let undo = self.own_look().into_iter().map(|k| json!({ "op": "unset", "profile": scope, "key": k }));
                self.link.ask("edit", json!({ "edits": undo.collect::<Vec<_>>() }));
            }
            Act::CreateActive => {
                if let Some(exe) = self.game().map(str::to_owned) {
                    self.create(&exe);
                }
            }
            Act::ChooseGame => return Ask::ChooseGame,
            Act::Visible(p) => {
                let on = self.config.get(&p, "visible") != &json!(false);
                self.edit_in(&p, "visible", json!(!on));
            }
            Act::Customize(p) => {
                (self.editor.scope, self.editor.tab) = (p, 0);
                return self.act(Act::Go(Page::Overlay));
            }
            Act::Remove(p) if sure => {
                self.link.ask("edit", json!({ "edits": [{ "op": "remove", "profile": p }] }));
            }
            Act::Quit if sure => {
                self.link.ask("quit", json!({}));
                return Ask::Close;
            }
            Act::Remove(_) | Act::Quit => self.confirm = Some(a),
            Act::Hotkey(k) => self.capture = Some(k),
            Act::Refresh(Some(ms)) => self.edit_in(GLOBAL, "refresh_ms", json!(ms)),
            Act::Refresh(None) => {
                if self.config.own(GLOBAL, "refresh_ms") {
                    let e = json!({ "op": "unset", "profile": GLOBAL, "key": "refresh_ms" });
                    self.link.ask("edit", json!({ "edits": [e] }));
                }
            }
            Act::Source(id) => {
                let mut off = self.config.get(GLOBAL, "disabled_sources").as_array().cloned().unwrap_or_default();
                match off.iter().position(|s| *s == id) {
                    Some(i) => drop(off.remove(i)),
                    None => off.push(id.into()),
                }
                self.edit_in(GLOBAL, "disabled_sources", off.into());
                self.link.ask("providers", json!({}));
            }
            Act::Report => self.link.ask("report", json!({})),
            Act::Launch => {
                self.link.launch();
                self.engine = Engine::Connecting;
            }
            Act::Timeline | Act::Osd | Act::Slide(_) => {}
        }
        Ask::Nothing
    }

    pub fn slider_range(&self, s: Slider) -> (f64, f64) {
        match s {
            // Más del doble taparía el juego. El archivo admite más.
            Slider::Scale => {
                let l = self.config.limits("overlay.scale", (0.5, 4.0));
                (l.0, l.1.min(2.5))
            }
            Slider::Opacity => self.config.limits("overlay.opacity", (0.1, 1.0)),
        }
    }

    fn slider_key(s: Slider) -> &'static str {
        if s == Slider::Scale { "overlay.scale" } else { "overlay.opacity" }
    }

    pub fn slider_value(&self, s: Slider) -> f64 {
        match self.sliding {
            Some((x, v)) if x == s => v,
            _ => self.config.number(&self.editor.scope, Self::slider_key(s), 1.0),
        }
    }

    /// `x` de 0 a 1 a lo largo de la barra.
    pub fn slide_to(&mut self, s: Slider, x: f32) {
        let (lo, hi) = self.slider_range(s);
        let v = lo + (hi - lo) * x.clamp(0.0, 1.0) as f64;
        self.sliding = Some((s, (v * 20.0).round() / 20.0));
    }

    /// Se guarda al soltar, no a cada paso.
    pub fn slide_end(&mut self) {
        if let Some((s, v)) = self.sliding.take() {
            self.edit(Self::slider_key(s), json!(v));
        }
    }

    pub fn step(&mut self, s: Slider, by: f64) {
        let (lo, hi) = self.slider_range(s);
        let v = ((self.slider_value(s) + by) * 20.0).round() / 20.0;
        self.edit(Self::slider_key(s), json!(v.clamp(lo, hi)));
    }

    /// Tecla elegida, o `None` para dejar la acción sin tecla.
    pub fn captured(&mut self, chord: Option<String>) {
        if let Some(a) = self.capture.take() {
            self.edit_in(GLOBAL, &format!("hotkeys.{a}"), json!(chord.unwrap_or_default()));
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, size: (f32, f32)) {
        const RAIL: f32 = 76.0;
        ui.c.fill(Rect::new(0.0, 0.0, size.0, size.1), 0.0, BACK);
        let main = Rect::new(RAIL, 0.0, size.0 - RAIL, size.1);
        ui.c.backdrop(main);
        ui.c.fill(Rect::new(RAIL - 1.0, 0.0, 1.0, size.1), 0.0, EDGE);
        for (i, p) in [Page::Home, Page::Overlay, Page::Games, Page::Settings].into_iter().enumerate() {
            let r = Rect::new(14.0, 22.0 + i as f32 * 56.0, 48.0, 48.0);
            let t = ui.tap(r, 14.0, Act::Go(p));
            let on = self.page == p;
            if on || t.hover {
                ui.c.fill(r, 14.0, if on { INK } else { FILL });
            }
            icon(
                ui.c,
                p,
                (r.x + 13.5, r.y + 13.5),
                if on {
                    BACK
                } else if t.hover {
                    INK
                } else {
                    FAINT
                },
            );
        }
        self.header(ui, main);
        let body = Rect::new(main.x, 72.0, main.w, main.h - 72.0);
        match self.page {
            Page::Home => self.home(ui, body),
            Page::Overlay => self.overlay(ui, body),
            Page::Games => self.games(ui, body),
            Page::Settings => self.settings(ui, body),
        }
        if let Some((t, _)) = &self.toast {
            let t = ui.c.cut(t, 15.0, 450, main.w - 120.0);
            let w = ui.c.width(&t, 15.0, 450) + 44.0;
            let r = Rect::new(main.x + (main.w - w) / 2.0, main.h - 72.0, w, 46.0);
            ui.c.fill(r, 23.0, INK);
            ui.c.text(r.x + w / 2.0, r.y + 28.5, &t, 15.0, 450, BACK, Align::Center);
        }
    }

    fn header(&mut self, ui: &mut Ui, r: Rect) {
        const Y: f32 = 48.0;
        let x = r.x + 44.0;
        let right = r.right() - 44.0;
        let (title, note) = match self.page {
            Page::Home => match (&self.engine, self.game()) {
                (Engine::Connecting, _) => ("Conectando…".to_owned(), String::new()),
                (Engine::Off(e), _) => ("Sin datos".into(), e.clone()),
                (_, None) if self.playing() => ("Juego abierto".into(), String::new()),
                (_, None) => ("Ningún juego abierto".into(), String::new()),
                (_, Some(exe)) => {
                    let own = self.profile() != GLOBAL;
                    let title = if own { self.profile().to_owned() } else { stem(exe).to_owned() };
                    let back = self.state["app"]["foreground"] == json!(false);
                    let mut note = if own { "perfil propio" } else { "ajustes generales" }.to_owned();
                    if back {
                        note.push_str(", en segundo plano");
                    }
                    (title, note)
                }
            },
            Page::Overlay => ("Overlay".into(), "así se verá en el juego".into()),
            Page::Games => ("Juegos".into(), "cada uno puede tener su propio overlay".into()),
            Page::Settings => ("Ajustes".into(), String::new()),
        };
        let title = ui.c.cut(&title, 17.0, 500, r.w * 0.4);
        let w = ui.text(x, Y, &title, 17.0, 500, INK);
        ui.text(x + w + 14.0, Y, &note, 15.0, 400, SOFT);
        if let Engine::Off(_) = self.engine {
            let w = ui.c.width("Abrir el motor", 15.0, 450) + 30.0;
            ui.button(right - w, Y - 23.0, "Abrir el motor", true, Act::Launch);
        } else if self.engine == Engine::On {
            let on = self.state["visible"] == json!(true);
            ui.switch(right, Y - 5.0, on, Act::ToggleOverlay);
            ui.right(right - 56.0, Y, "Overlay", 15.0, 400, SOFT);
        }
    }

    pub fn scroll_by(&mut self, d: f32) -> bool {
        let to = (self.scroll + d).clamp(0.0, self.overflow.max(0.0));
        std::mem::replace(&mut self.scroll, to) != to
    }
}

/// Dibujos de 21 px, de una sola línea.
fn icon(c: &Canvas, p: Page, at: (f32, f32), color: Color) {
    const K: f32 = 21.0 / 24.0;
    let to = |x: f32, y: f32| (at.0 + x * K, at.1 + y * K);
    let line = |p: &[(f32, f32)]| c.lines(&p.iter().map(|p| to(p.0, p.1)).collect::<Vec<_>>(), 1.5, color);
    let ring = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        let (x, y) = to(x, y);
        c.stroke(Rect::new(x, y, w * K, h * K), r * K, 1.5, color);
    };
    match p {
        Page::Home => line(&[(3.0, 13.0), (7.0, 13.0), (10.0, 5.0), (14.0, 19.0), (17.0, 13.0), (21.0, 13.0)]),
        Page::Overlay => {
            ring(3.0, 4.5, 18.0, 15.0, 3.0);
            line(&[(7.0, 9.0), (12.0, 9.0)]);
            line(&[(7.0, 12.5), (10.0, 12.5)]);
        }
        Page::Games => {
            ring(2.5, 7.0, 19.0, 11.0, 5.5);
            line(&[(8.0, 10.7), (8.0, 14.3)]);
            line(&[(6.2, 12.5), (9.8, 12.5)]);
            c.disc(to(16.0, 12.5), 1.4, color);
        }
        Page::Settings => {
            line(&[(4.0, 7.0), (13.0, 7.0)]);
            line(&[(17.0, 7.0), (20.0, 7.0)]);
            line(&[(4.0, 17.0), (7.0, 17.0)]);
            line(&[(11.0, 17.0), (20.0, 17.0)]);
            ring(13.0, 5.0, 4.0, 4.0, 2.0);
            ring(7.0, 15.0, 4.0, 4.0, 2.0);
        }
    }
}
