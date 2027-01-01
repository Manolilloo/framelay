//! Estado de la ventana y qué hace cada control. No sabe nada de mensajes de Windows.

use crate::{
    canvas::*,
    config::*,
    data::*,
    editor::Editor,
    gallery::showroom,
    link::{Engine, Inbox, Link, Reply, Wish},
    scene::Scene,
    support::Cup,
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
    /// Elegir un color, a partir de este.
    Color(u32),
    /// Dejar un texto en el portapapeles, o traer el que haya.
    Copy(String),
    Paste,
    /// Pedir un permiso a Windows, delante de esta ventana.
    Setup(Need),
    /// Abrir la página de donaciones.
    Support,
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
    pub cup: Cup,
    pub mail: crate::mail::Mail,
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
    /// Permiso que se está pidiendo ahora mismo.
    pub asking: Option<Need>,
    asked: bool,
    /// Cambios enviados al motor que aún no ha confirmado.
    saving: usize,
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
            editor: Editor::default(),
            scenery: Scene::default(),
            cup: Cup::default(),
            mail: crate::mail::Mail::default(),
            capture: None,
            confirm: None,
            toast: None,
            scroll: 0.0,
            overflow: 0.0,
            hits: vec![],
            timeline: Rect::default(),
            hidden: false,
            report: None,
            asking: None,
            asked: false,
            saving: 0,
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
            (false, Page::Overlay) if self.editor.gallery => showroom(),
            (false, Page::Overlay) => self.editor.draft.design().map_or(vec![], |d| d.needs()),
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
            self.saving = 0;
        }
        if let Some(d) = i.devices {
            self.devices = d;
        }
        if let Some(s) = i.state {
            self.state = s;
        }
        // Lo que llega con la última confirmación ya lo incluye todo. Antes sería volver atrás.
        self.saving = self.saving.saturating_sub(i.replies.iter().filter(|r| r.cmd == "edit").count());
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
            if self.page == Page::Overlay {
                self.observe();
            }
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
        if self.saving > 0 {
            return;
        }
        self.config = Config(c);
        if self.config.profile(&self.editor.scope).is_none() {
            self.editor.scope = GLOBAL.into();
        }
        if !self.editor.dragging() && self.editor.sliding.is_none() && self.editor.entry.is_none() {
            let (sheets, tab) = self.sheets();
            self.editor.draft.load(sheets, tab);
        }
        self.wish();
    }

    /// El archivo se puede cambiar a mano o con `framelay-cli`: al volver a mirar se lee otra vez.
    pub fn refresh(&self) {
        if self.engine == Engine::On && self.page != Page::Home {
            self.link.ask("config", json!({}));
        }
    }

    fn reply(&mut self, r: Reply) {
        if r.cmd == "setup" {
            self.asking = None;
        }
        if r.cmd == "mail" {
            self.mail.sending = false;
            if r.result.is_ok() {
                self.mail.text.clear();
            }
        }
        match (r.cmd, r.result) {
            ("setup" | "mail", Ok(v)) => self.say(v.as_str().unwrap_or_default()),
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

    /// Permisos y versión, según el motor.
    pub fn setup(&self, key: &str) -> &str {
        self.state["setup"][key].as_str().unwrap_or_default()
    }

    /// La versión nueva, si solo falta instalarla.
    pub fn ready(&self) -> Option<&str> {
        let u = &self.state["setup"]["update"];
        u["version"].as_str().filter(|_| u["phase"] == "ready")
    }

    pub fn profile(&self) -> &str {
        self.state["profile"].as_str().unwrap_or(GLOBAL)
    }

    fn edit_in(&mut self, profile: &str, key: &str, v: Value) {
        self.edit_all(profile, vec![(key, v)]);
    }

    /// Varias opciones de un perfil a la vez.
    pub fn edit_all(&mut self, profile: &str, list: Vec<(&str, Value)>) {
        if self.engine != Engine::On {
            return self.say("El motor no está abierto: no se puede guardar");
        }
        let mut edits = vec![];
        for (key, v) in list {
            self.config.set(profile, key, &v);
            edits.push(json!({ "op": "set", "profile": profile, "key": key, "value": v }));
        }
        self.send(edits);
    }

    fn send(&mut self, edits: Vec<Value>) {
        self.saving += 1;
        self.link.ask("edit", json!({ "edits": edits }));
    }

    /// Opciones de aspecto que un perfil tiene distintas de las generales.
    pub fn own_look(&self) -> Vec<&'static str> {
        let keys = [
            "pages",
            "page",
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

    /// Muestra los diseños del perfil elegido, desde el principio.
    fn reopen(&mut self) {
        let (sheets, tab) = self.sheets();
        self.editor.draft = Default::default();
        self.editor.draft.load(sheets, tab);
        self.changed();
    }

    pub fn create(&mut self, exe: &str) {
        if self.engine != Engine::On {
            return self.say("El motor no está abierto: no se puede guardar");
        }
        let name = stem(exe).to_owned();
        self.send(vec![json!({ "op": "add", "profile": name, "exe": exe })]);
    }

    pub fn act(&mut self, a: Act) -> Ask {
        // Borrar y cerrar piden una segunda pulsación. Cualquier otra cosa lo cancela.
        let sure = self.confirm.take().as_ref() == Some(&a);
        self.capture = None;
        if !matches!(a, Act::Type(_)) {
            self.finish(true);
        }
        match a {
            Act::Go(p) => {
                if self.page != p {
                    (self.page, self.scroll, self.back) = (p, 0.0, None);
                    self.editor.gallery = false;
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
                self.editor.scope = s;
                self.reopen();
            }
            Act::Tab(i) => {
                if self.editor.gallery {
                    self.browse(false);
                }
                let d = &mut self.editor.draft;
                if d.tab != i || d.chosen.is_some() {
                    d.open(i);
                    self.changed();
                    // Con el que se empieza es el que se está viendo: el juego cambia a la vez.
                    let name = self.editor.draft.sheets.get(i).map(|s| json!(s.name));
                    if let Some(name) = name.filter(|n| self.config.get(&self.editor.scope, "page") != n) {
                        self.edit_in(&self.editor.scope.clone(), "page", name);
                    }
                }
            }
            Act::Stock(i) => self.add(i),
            Act::Sets(v) => self.editor.sets = v,
            Act::Start(i) => self.start(i),
            Act::Piece(i) => {
                if self.editor.draft.chosen != Some(i) {
                    self.editor.draft.chosen = Some(i);
                    self.changed();
                }
            }
            Act::Empty | Act::Osd | Act::Mover | Act::Grip => {
                if self.editor.draft.chosen.take().is_some() {
                    self.changed();
                }
            }
            Act::Set(s) => self.set(s),
            Act::Do(d) => return self.order(d),
            Act::Open(p) => self.editor.open = if self.editor.open == Some(p) { None } else { Some(p) },
            Act::Metric(m) => self.pick(m),
            Act::Type(f) => self.begin(f),
            Act::Idea(v) => self.mail.idea = v,
            Act::Send => {
                if let Some(args) = self.letter() {
                    self.link.tool("mail", args, 0);
                }
            }
            Act::Whole(v) => self.editor.whole = v,
            Act::Sky(i) => self.editor.sky = i,
            Act::Inherit => {
                let scope = &self.editor.scope;
                let undo = self.own_look().into_iter().map(|k| json!({ "op": "unset", "profile": scope, "key": k }));
                let undo = undo.collect();
                self.send(undo);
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
                self.editor.scope = p;
                self.reopen();
                return self.act(Act::Go(Page::Overlay));
            }
            Act::Remove(p) if sure => {
                self.send(vec![json!({ "op": "remove", "profile": p })]);
            }
            Act::Quit if sure => {
                self.link.ask("quit", json!({}));
                return Ask::Close;
            }
            // Instala un driver: que no sea por una pulsación sin querer.
            Act::Setup(Need::Sensors) if !sure => self.confirm = Some(a),
            Act::Setup(n) => {
                if self.asking.is_none() {
                    self.asking = Some(n);
                    return Ask::Setup(n);
                }
            }
            Act::AutoUpdate => {
                let on = self.config.get(GLOBAL, "auto_update") != &json!(false);
                self.edit_in(GLOBAL, "auto_update", json!(!on));
            }
            Act::Update => {
                if self.ready().is_some() {
                    self.say("Framelay se cerrará un momento y se abrirá solo");
                }
                self.link.ask("update", json!({}));
            }
            Act::Remove(_) | Act::Quit => self.confirm = Some(a),
            Act::Hotkey(k) => self.capture = Some(k),
            Act::Refresh(Some(ms)) => self.edit_in(GLOBAL, "refresh_ms", json!(ms)),
            Act::Refresh(None) => {
                if self.config.own(GLOBAL, "refresh_ms") {
                    self.send(vec![json!({ "op": "unset", "profile": GLOBAL, "key": "refresh_ms" })]);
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
            Act::Support if self.cup.ask(Instant::now()) => return Ask::Support,
            Act::Launch => {
                self.link.launch();
                self.engine = Engine::Connecting;
            }
            Act::Timeline | Act::Slide(_) | Act::Support => {}
        }
        Ask::Nothing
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
        for (i, p) in [Page::Home, Page::Overlay, Page::Games, Page::Settings, Page::Mail].into_iter().enumerate() {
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
            Page::Mail => self.mail(ui, body),
        }
        self.support(ui, size.1);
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
        // El editor necesita más sitio que las listas.
        let edge = if self.page == Page::Overlay { 28.0 } else { 44.0 };
        let x = r.x + edge;
        let right = r.right() - edge;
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
            Page::Overlay if self.editor.scope != GLOBAL => {
                ("Overlay".into(), format!("solo en {}", self.editor.scope))
            }
            Page::Overlay => ("Overlay".into(), "así se verá en el juego".into()),
            Page::Games => ("Juegos".into(), "cada uno puede tener su propio overlay".into()),
            Page::Settings => ("Ajustes".into(), String::new()),
            Page::Mail => ("Avisar de un fallo".into(), "me llega directo".into()),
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
            let w = ui.right(right - 56.0, Y, "Overlay", 15.0, 400, SOFT);
            if let Some(v) = self.ready() {
                let label = format!("Actualizar a la {v}");
                let bw = ui.c.width(&label, 15.0, 450) + 30.0;
                ui.button(right - 56.0 - w - 24.0 - bw, Y - 23.0, &label, true, Act::Update);
            }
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
        Page::Mail => {
            line(&[
                (8.0, 20.5),
                (8.0, 17.0),
                (3.0, 17.0),
                (3.0, 5.0),
                (21.0, 5.0),
                (21.0, 17.0),
                (12.0, 17.0),
                (8.0, 20.5),
            ]);
            line(&[(12.0, 8.0), (12.0, 11.5)]);
            c.disc(to(12.0, 14.0), 0.9, color);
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
