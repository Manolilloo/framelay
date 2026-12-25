//! Pantalla del overlay: un panel que se monta con piezas. Lo que se ve lo dibuja el mismo código que
//! en el juego. Aquí, la escena y lo que se hace con el ratón; las opciones están en `inspect`.

use crate::{
    app::App,
    canvas::*,
    config::GLOBAL,
    draft::{Draft, Sheet},
    inspect::Entry,
    link::Engine,
    scene::SKIES,
    ui::*,
};
use framelay_osd::{Advice, Advisor, Design, Feed, Keep, Kind, Layout, Piece, Row, layout, paint, paint_piece};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use windows::{Win32::Graphics::Direct2D::ID2D1RenderTarget, core::Interface};

const OPTIONS: f32 = 300.0;
/// Lo que tarda una pieza en apartarse.
const SLIP: Duration = Duration::from_millis(180);
/// Puntos que se guardan de cada gráfica de la vista previa: un minuto.
const TRAIL: usize = 120;
/// Recorrido a partir del cual una pulsación es un arrastre.
const SLACK: f32 = 5.0;

type Line = &'static [(f32, f32)];
/// Piezas que se ofrecen: nombre, para qué sirven y su dibujo.
const STOCK: [(&str, &str, &[Line]); 16] = [
    (
        "Cifra grande",
        "Los FPS u otro dato",
        &[
            &[(2.5, 7.5), (4.0, 6.0), (4.0, 14.0)],
            &[(8.0, 6.0), (12.0, 6.0), (12.0, 9.8), (8.0, 9.8), (8.0, 14.0), (12.0, 14.0)],
            &[(15.5, 7.5), (17.0, 6.0), (17.0, 14.0)],
        ],
    ),
    ("Gráfica", "Línea o barras", &[&[(2.0, 13.0), (6.0, 8.0), (10.0, 11.0), (13.0, 5.0), (18.0, 12.0)]]),
    (
        "Fila de datos",
        "Varios seguidos",
        &[
            &[(3.0, 7.0), (6.0, 7.0)],
            &[(3.0, 12.0), (6.0, 12.0)],
            &[(9.0, 7.0), (12.0, 7.0)],
            &[(9.0, 12.0), (12.0, 12.0)],
            &[(15.0, 7.0), (17.0, 7.0)],
            &[(15.0, 12.0), (17.0, 12.0)],
        ],
    ),
    ("Barra", "Un componente por línea", &[]),
    ("Dato", "Nombre y valor", &[&[(3.0, 10.0), (9.0, 10.0)], &[(14.0, 10.0), (17.0, 10.0)]]),
    ("Memoria", "Lo usado del total", &[]),
    (
        "Consejo",
        "Qué va al límite",
        &[
            &[(7.5, 14.0), (7.0, 11.5), (5.2, 9.5), (5.2, 6.0), (7.5, 3.6), (10.0, 3.0)],
            &[(10.0, 3.0), (12.5, 3.6), (14.8, 6.0), (14.8, 9.5), (13.0, 11.5), (12.5, 14.0), (7.5, 14.0)],
            &[(8.5, 17.0), (11.5, 17.0)],
        ],
    ),
    ("Título", "Texto libre", &[&[(4.0, 5.0), (16.0, 5.0)], &[(10.0, 5.0), (10.0, 16.0)]]),
    ("Separador", "Una línea o un hueco", &[&[(2.0, 10.0), (18.0, 10.0)]]),
    (
        "Pulso",
        "La línea va a la cifra",
        &[
            &[(1.0, 11.0), (4.0, 11.0), (6.0, 5.0), (8.0, 15.0), (9.5, 11.0), (12.0, 11.0)],
            &[(15.0, 7.5), (17.0, 6.0), (17.0, 15.0)],
        ],
    ),
    (
        "Aros",
        "Hasta tres, con su lista",
        &[
            &[(10.0, 2.5), (14.5, 4.0), (17.3, 8.0), (17.0, 12.5), (14.0, 16.2), (9.5, 17.4), (5.0, 15.6), (2.8, 12.0)],
            &[(10.0, 6.5), (12.6, 7.6), (13.6, 10.3), (12.3, 12.7), (9.8, 13.6)],
        ],
    ),
    (
        "Arco",
        "Un cuentarrevoluciones",
        &[
            &[(3.2, 15.0), (2.4, 10.5), (4.5, 6.0), (8.0, 3.8), (12.0, 3.8), (15.5, 6.0), (17.6, 10.5), (16.8, 15.0)],
            &[(10.0, 12.5), (13.5, 8.5)],
        ],
    ),
    (
        "Niveles",
        "Columnas de ecualizador",
        &[&[(4.0, 16.0), (4.0, 7.0)], &[(10.0, 16.0), (10.0, 3.5)], &[(16.0, 16.0), (16.0, 10.5)]],
    ),
    (
        "Mosaico",
        "Fichas con fondo propio",
        &[
            &[(3.0, 3.5), (9.0, 3.5), (9.0, 16.5), (3.0, 16.5), (3.0, 3.5)],
            &[(12.0, 3.5), (17.0, 3.5), (17.0, 8.5), (12.0, 8.5), (12.0, 3.5)],
            &[(12.0, 11.5), (17.0, 11.5), (17.0, 16.5), (12.0, 16.5), (12.0, 11.5)],
        ],
    ),
    (
        "Rótulo",
        "Como en una retransmisión",
        &[
            &[(3.6, 6.0), (10.0, 6.0), (8.4, 14.0), (2.0, 14.0), (3.6, 6.0)],
            &[(13.0, 6.0), (18.0, 6.0), (16.4, 14.0), (11.4, 14.0), (13.0, 6.0)],
        ],
    ),
    (
        "Tabla",
        "Un color por componente",
        &[
            &[(3.0, 5.0), (6.0, 5.0)],
            &[(3.0, 10.0), (6.0, 10.0)],
            &[(3.0, 15.0), (6.0, 15.0)],
            &[(9.5, 5.0), (17.0, 5.0)],
            &[(9.5, 10.0), (17.0, 10.0)],
            &[(9.5, 15.0), (14.0, 15.0)],
        ],
    ),
];
/// Las primeras se combinan entre sí; desde aquí, cada una es un diseño entero.
const WHOLE: usize = 9;

fn stock(i: usize) -> Piece {
    const KINDS: [Kind; 16] = [
        Kind::Big,
        Kind::Chart,
        Kind::Stats,
        Kind::Row,
        Kind::Row,
        Kind::Wide,
        Kind::Tip,
        Kind::Title,
        Kind::Sep,
        Kind::Pulse,
        Kind::Rings,
        Kind::Gauge,
        Kind::Levels,
        Kind::Tiles,
        Kind::Banner,
        Kind::Table,
    ];
    if i == 4 { Piece::plain("GPU.Power") } else { Piece::new(KINDS[i.min(15)]) }
}

/// Nombre de una pieza ya puesta.
pub fn title(p: &Piece) -> &'static str {
    let i = match p.kind {
        Kind::Big => 0,
        Kind::Chart => 1,
        Kind::Stats => 2,
        Kind::Row if p.bar => 3,
        Kind::Row => 4,
        Kind::Wide => 5,
        Kind::Tip => 6,
        Kind::Title => 7,
        Kind::Sep => 8,
        Kind::Pulse => 9,
        Kind::Rings => 10,
        Kind::Gauge => 11,
        Kind::Levels => 12,
        Kind::Tiles => 13,
        Kind::Banner => 14,
        Kind::Table => 15,
    };
    STOCK[i].0
}

/// Lo que se está arrastrando.
#[derive(Clone, Debug)]
enum Load {
    /// Una pieza del panel, en el sitio que ocupa ahora.
    Piece(usize),
    /// Una nueva, y su sitio si ya está sobre el panel.
    New(usize, Option<usize>),
    /// El panel, desde este sitio.
    Panel((f32, f32)),
    /// Su ancho, con la escala del principio.
    Width(f32, f32),
}

#[derive(Clone, Debug)]
pub struct Grab {
    load: Load,
    start: (f32, f32),
    now: (f32, f32),
    /// Por dónde se ha cogido la pieza.
    held: (f32, f32),
    moving: bool,
}

/// Preparación para cambiar el aspecto de un perfil.
pub struct Editor {
    pub scope: String,
    pub draft: Draft,
    pub sky: usize,
    /// Se ve la pantalla entera en vez de su tamaño real.
    pub whole: bool,
    /// Pantalla principal: ancho y alto en píxeles, y escala de Windows.
    pub screen: (f32, f32, f32),
    /// Escala de Windows donde está la ventana.
    pub zoom: f32,
    /// Windows tiene quitadas las animaciones.
    pub still: bool,
    pub open: Option<Pick>,
    pub entry: Option<Entry>,
    pub sliding: Option<Slider>,
    /// Se está eligiendo con qué diseño empezar.
    pub gallery: bool,
    /// En la paleta se ven las piezas que son un diseño entero.
    pub sets: bool,
    grab: Option<Grab>,
    /// Lo que han llegado a ocupar las cifras, y con qué diseño y escala.
    keep: Keep,
    kept: Option<(Design, f32)>,
    trails: HashMap<String, Vec<f32>>,
    advisor: Advisor,
    /// Lo dibujado la última vez: el paisaje, el panel, su escala y el sitio de cada pieza.
    view: Rect,
    osd: Rect,
    scale: f32,
    areas: Vec<Option<Rect>>,
    palette: Rect,
    /// Dónde se ve cada pieza, contando el movimiento, y desde dónde viene.
    shown: Vec<Option<Rect>>,
    from: Vec<Option<Rect>>,
    moved: Option<Instant>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            scope: GLOBAL.into(),
            draft: Draft::default(),
            sky: 0,
            whole: false,
            screen: (1920.0, 1080.0, 1.0),
            zoom: 1.0,
            still: false,
            open: None,
            entry: None,
            sliding: None,
            gallery: false,
            sets: false,
            grab: None,
            keep: Keep::new(),
            kept: None,
            trails: HashMap::new(),
            advisor: Advisor::default(),
            view: Rect::default(),
            osd: Rect::default(),
            scale: 1.0,
            areas: vec![],
            palette: Rect::default(),
            shown: vec![],
            from: vec![],
            moved: None,
        }
    }
}

/// Cifras de muestra para lo que solo existe con un juego abierto. La pantalla lo advierte.
pub fn sample(metric: &str) -> Option<Row> {
    let (value, unit) = match metric {
        "Performance.FPS" | "Performance.FPS.Displayed" => (144.0, "frames_per_second"),
        "Performance.FPS.Low1" => (112.0, "frames_per_second"),
        "Performance.FPS.Low01" => (96.0, "frames_per_second"),
        "Performance.FPS.Average" => (138.0, "frames_per_second"),
        "Performance.Frametime" => (6.9, "millisecond"),
        "Performance.Frametime.Max" => (15.2, "millisecond"),
        "Performance.CPUBusy" => (4.1, "millisecond"),
        "Performance.GPUBusy" => (6.4, "millisecond"),
        "Performance.DisplayLatency" => (18.0, "millisecond"),
        _ => return None,
    };
    let s = json!({ "metric": metric, "category": "performance", "device": "app", "unit": unit, "status": "valid", "value": value });
    Row::deserialize(json!({ "label": metric, "request": metric, "sensor": s })).ok()
}

/// Un ritmo de muestra alrededor de `v`, con un tirón si son tiempos.
pub fn wave(metric: &str, v: f32) -> Vec<f32> {
    let one = |i: usize| match i {
        118 if metric.contains("Frametime") => v * 2.2,
        _ => v * (1.0 + ((i * 37 % 11) as f32 - 5.0) * 0.019),
    };
    (0..160).map(one).collect()
}

/// Filas de la vista previa, y si alguna es de muestra.
pub fn preview(rows: &[Row], needs: &[String]) -> (Vec<Row>, bool) {
    let mut all: Vec<Row> = rows.to_vec();
    let mut example = false;
    for m in needs {
        let own = all.iter().position(|r| r.request == *m);
        if own.is_none_or(|i| all[i].number().is_none())
            && let Some(s) = sample(m)
        {
            example = true;
            match own {
                Some(i) => all[i] = s,
                None => all.push(s),
            }
        }
    }
    (all, example)
}

/// Se pega a los bordes y al centro si le falta poco. `free`: puntos que puede recorrer.
fn snap(v: f32, free: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    [0.0, 0.5, 1.0].into_iter().find(|s| (v - s).abs() * free < 9.0).unwrap_or(v)
}

/// Sitio que ocuparía lo que se lleva en `p`, contando solo las demás piezas. `half`: si va a media
/// línea o, en una tira, si va debajo de las demás.
fn slot(areas: &[Option<Rect>], half: impl Fn(usize) -> bool, strip: bool, me: Option<usize>, p: (f32, f32)) -> usize {
    let mut n = 0;
    let below = |i: usize| strip && half(i);
    let under = areas.iter().enumerate().filter(|a| below(a.0)).filter_map(|a| a.1.as_ref());
    let down = under.map(|a| a.y).reduce(f32::min).is_some_and(|y| p.1 >= y);
    for (i, a) in areas.iter().enumerate().filter(|a| Some(a.0) != me) {
        if let Some(a) = a {
            let (left, above) = (p.0 < a.x + a.w / 2.0, p.1 < a.y + a.h / 2.0);
            let line = p.1 < a.bottom() && if half(i) { left } else { above };
            let here = match (strip, down) {
                (false, _) => p.1 < a.y || line,
                (true, true) => below(i) && above,
                (true, false) => !below(i) && left,
            };
            if here {
                return n;
            }
        }
        n += 1;
    }
    n
}

impl App {
    /// Las páginas del perfil como diseños, y con cuál se empieza.
    pub fn sheets(&self) -> (Vec<Sheet>, usize) {
        let scope = &self.editor.scope;
        let pages = self.config.get(scope, "pages").as_array().map_or(&[][..], Vec::as_slice);
        let first = self.config.get(scope, "page").as_str().unwrap_or_default();
        let all: Vec<Sheet> = pages.iter().map(|p| self.sheet(p)).collect();
        let tab = all.iter().position(|s| s.name == first).unwrap_or(0);
        (all, tab)
    }

    /// Lo que diga la configuración general, para los diseños que no digan otra cosa.
    pub fn base(&self) -> Design {
        let scope = &self.editor.scope;
        let number = |k, d| self.config.number(scope, k, d) as f32;
        let place = self.config.get(scope, "overlay.position").as_str().unwrap_or("top-left");
        let font = number("overlay.font_size", 16.0) * number("overlay.scale", 1.0);
        Design::base(place, font, number("overlay.opacity", 0.85))
    }

    fn sheet(&self, page: &Value) -> Sheet {
        let scope = &self.editor.scope;
        let list = |v: &Value| Vec::<String>::deserialize(v).unwrap_or_default();
        let base = self.base();
        let design = Design::read(&page["design"], &base).unwrap_or_else(|| {
            let on = self.config.get(scope, "graphs.enabled") == &json!(true);
            let graphs = if on { list(self.config.get(scope, "graphs.metrics")) } else { vec![] };
            let style = self.config.get(scope, "style.design").as_str().unwrap_or_default();
            Design::from_metrics(&list(&page["metrics"]), &graphs, style, &base)
        });
        // Como quedaría escrito: así se puede comparar.
        let design = Design::read(&design.write(), &base).unwrap_or(design);
        Sheet { name: page["name"].as_str().unwrap_or_default().into(), design }
    }

    /// Guarda lo hecho en el editor, si ha cambiado algo.
    pub fn save(&mut self) {
        if self.engine != Engine::On {
            self.editor.draft.revert();
            return self.say("El motor no está abierto: no se puede guardar");
        }
        if self.editor.draft.commit() {
            self.store();
        }
    }

    /// Envía los diseños al motor: el juego los enseña al momento.
    pub fn store(&mut self) {
        let scope = self.editor.scope.clone();
        let old = self.config.get(&scope, "pages").as_array().cloned().unwrap_or_default();
        let kept = |s: &Sheet| old.iter().find(|p| self.sheet(p) == *s).cloned();
        let d = &self.editor.draft;
        let first = d.sheets.get(d.tab).map(|s| s.name.clone()).unwrap_or_default();
        let mut list = vec![("pages", d.value(kept)), ("page", json!(first))];
        let charts = d.design().is_some_and(|d| d.charts().next().is_some());
        if charts && self.config.get(&scope, "graphs.enabled") != &json!(true) {
            list.push(("graphs.enabled", json!(true)));
        }
        self.edit_all(&scope, list);
        self.wish();
    }

    /// Incorpora las lecturas nuevas a la vista previa.
    pub fn observe(&mut self) {
        let Some(d) = self.editor.draft.design() else { return };
        let (rows, _) = preview(&self.rows, &d.needs());
        let charts: Vec<String> = d.charts().map(str::to_owned).collect();
        let e = &mut self.editor;
        e.advisor.update(Advice::of(&rows), Instant::now());
        e.trails.retain(|m, _| charts.contains(m));
        for m in charts {
            let real = self.rows.iter().find(|r| r.request == m).and_then(Row::number);
            // El ritmo de cada fotograma no llega hasta aquí: siempre es de muestra.
            let example = m == "Performance.Frametime" || real.is_none();
            let v = real.or_else(|| sample(&m)?.number());
            let t = e.trails.entry(m.clone()).or_default();
            match v {
                Some(v) if example => *t = wave(&m, v as f32),
                Some(v) => {
                    if t.len() >= TRAIL {
                        t.drain(..=t.len() - TRAIL);
                    }
                    t.push(v as f32);
                }
                None => t.clear(),
            }
        }
    }

    pub fn overlay(&mut self, ui: &mut Ui, r: Rect) {
        let (x, right) = (r.x + 28.0, r.right() - 28.0);
        let wide = r.w > 1080.0;
        let side = if wide { 208.0 } else { 158.0 };
        // Diseños y deshacer.
        let (undo, redo) = (self.editor.draft.can_undo(), self.editor.draft.can_redo());
        const BACK_LINES: &[Line] = &[
            &[(7.5, 4.5), (4.0, 8.0), (7.5, 11.5)],
            &[(4.0, 8.0), (12.0, 8.0), (15.0, 9.5), (16.0, 12.0), (15.0, 14.5), (12.0, 16.0), (8.0, 16.0)],
        ];
        const AGAIN: &[Line] = &[
            &[(12.5, 4.5), (16.0, 8.0), (12.5, 11.5)],
            &[(16.0, 8.0), (8.0, 8.0), (5.0, 9.5), (4.0, 12.0), (5.0, 14.5), (8.0, 16.0), (12.0, 16.0)],
        ];
        let d = &self.editor.draft;
        let mut tabs: Vec<_> = d
            .sheets
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.clone(), i == d.tab && !self.editor.gallery, Act::Tab(i)))
            .collect();
        tabs.push(("+ Nuevo".into(), self.editor.gallery, Act::Do(Do::New)));
        let top = r.y + 6.0 + ui.chips((x, r.y + 6.0), right - x - 96.0, tabs) + 18.0;
        ui.icon(right - 78.0, r.y + 6.0, BACK_LINES, undo, Act::Do(Do::Undo));
        ui.icon(right - 36.0, r.y + 6.0, AGAIN, redo, Act::Do(Do::Redo));
        if self.editor.gallery {
            return self.showcase(ui, Rect::new(x, top, right - x, r.bottom() - top));
        }
        let bottom = r.bottom() - 20.0;
        let palette = Rect::new(x, top, side, bottom - top);
        let column = Rect::new(right - OPTIONS - 4.0, top - 6.0, OPTIONS + 32.0, r.bottom() - top + 6.0);
        let stage = Rect::new(palette.right() + 22.0, top, column.x - palette.right() - 40.0, bottom - top);
        self.editor.palette = palette;
        self.palette(ui, palette, wide);
        let l = self.stage(ui, stage);
        let scroll = self.scroll;
        let end = ui.inside(column, |ui| self.options(ui, (column.x + 4.0, column.y + 6.0 - scroll), OPTIONS - 4.0));
        self.overflow = end + scroll + 32.0 - column.bottom();
        self.scroll = scroll.min(self.overflow.max(0.0));
        if let Some(l) = l {
            self.ghost(ui, &l);
        }
    }

    fn palette(&mut self, ui: &mut Ui, r: Rect, wide: bool) {
        let taking = |g: &Grab| g.moving && matches!(g.load, Load::Piece(_));
        if let Some(g) = self.editor.grab.as_ref().filter(|g| taking(g)) {
            let over = r.has(g.now);
            ui.c.fill(r, 16.0, FILL.fade(0.5));
            ui.c.stroke(r.inset(1.0), 16.0, 2.0, if over { ACCENT } else { SOFT.fade(0.7) });
            let ink = if over { ACCENT } else { INK };
            for (k, s) in ["Suelta aquí", "para quitarla"].into_iter().enumerate() {
                let y = r.y + r.h / 2.0 + k as f32 * 21.0;
                ui.c.text(r.x + r.w / 2.0, y, s, 15.0, 500, ink, Align::Center);
            }
            return;
        }
        let sets = self.editor.sets;
        ui.segments(r.x, r.y, vec![("Sueltas", !sets, Act::Sets(false)), ("Enteras", sets, Act::Sets(true))]);
        let mut y = r.y + CHIP + 10.0;
        y += ui.c.paragraph((r.x, y, r.w), "Arrástralas al panel o púlsalas.", 14.0, 400, SOFT) + 12.0;
        let (first, count) = if sets { (WHOLE, STOCK.len() - WHOLE) } else { (0, WHOLE) };
        let n = count as f32;
        let h = ((r.bottom() - y + 6.0) / n - 6.0).clamp(30.0, 50.0);
        for (i, (name, hint, lines)) in STOCK.iter().enumerate().skip(first).take(count) {
            let b = Rect::new(r.x, y, r.w, h);
            let t = ui.tap(b, 12.0, Act::Stock(i));
            let b = if t.down { b.inset(1.0) } else { b };
            ui.c.fill(b, 12.0, if t.hover { FILL.fade(2.0) } else { FILL });
            let at = (b.x + 12.0, b.y + h / 2.0 - 10.0);
            ui.c.sketch(at, 1.0, lines, 1.6, SOFT);
            // Las dos con barra se entienden mejor macizas.
            if lines.is_empty() {
                let high = if i == 3 { 4.0 } else { 7.0 };
                let bar = Rect::new(at.0 + 1.0, at.1 + 10.0 - high / 2.0, 18.0, high);
                ui.c.fill(bar, high / 2.0, SOFT.fade(0.4));
                ui.c.fill(Rect { w: 11.0, ..bar }, high / 2.0, SOFT);
            }
            let two = wide && h >= 44.0;
            ui.text(b.x + 44.0, b.y + h / 2.0 + if two { -1.5 } else { 5.0 }, name, 15.0, 450, INK);
            if two {
                let hint = ui.c.cut(hint, 13.0, 400, r.w - 54.0);
                ui.text(b.x + 44.0, b.y + h / 2.0 + 15.0, &hint, 13.0, 400, SOFT);
            }
            y += h + 6.0;
        }
    }

    /// El paisaje con el panel. Devuelve cómo ha quedado colocado.
    fn stage(&mut self, ui: &mut Ui, r: Rect) -> Option<Layout> {
        let (sw, sh, windows) = self.editor.screen;
        let whole = self.editor.whole;
        // Al pie: cómo se mira y sobre qué.
        let views = vec![("De cerca", !whole, Act::Whole(false)), ("Pantalla entera", whole, Act::Whole(true))];
        let skies: Vec<_> = SKIES.iter().enumerate().map(|(i, s)| (*s, i == self.editor.sky, Act::Sky(i))).collect();
        let sum = |ui: &mut Ui, l: &[(&str, bool, Act)]| {
            l.iter().map(|i| ui.c.width(i.0, 14.0, 450) + 24.0).sum::<f32>() + 6.0
        };
        let one = sum(ui, &views) + 10.0 + sum(ui, &skies) <= r.w;
        let foot = if one { 70.0 } else { 112.0 };
        let room = Rect::new(r.x, r.y, r.w, r.h - foot);
        let view = if whole {
            let k = (room.w / sw).min(room.h / sh);
            Rect::new(room.x + (room.w - sw * k) / 2.0, room.y + (room.h - sh * k) / 2.0, sw * k, sh * k)
        } else {
            room
        };
        let y = room.bottom() + 12.0;
        let w = ui.segments(r.x, y, views);
        let next = if one { (r.x + w + 10.0, y) } else { (r.x, y + 42.0) };
        ui.segments(next.0, next.1, skies);
        self.scenery.paint(ui.c, view, self.editor.sky);
        ui.tap(view, 18.0, Act::Empty);
        self.editor.view = view;

        let d = self.editor.draft.design()?.clone();
        let (rows, example) = preview(&self.rows, &d.needs());
        let e = &mut self.editor;
        // Puntos de esta ventana por cada píxel del juego.
        let per = if whole { view.w / sw } else { 1.0 / e.zoom };
        let k = windows * per;
        if e.kept.as_ref().is_none_or(|(a, b)| *a != d || *b != k) {
            e.keep.clear();
            e.kept = Some((d.clone(), k));
        }
        let feed =
            Feed { rows: &rows, trails: &e.trails, advice: e.advisor.now, notice: None, editing: true, charts: true };
        let gap = e.margin();
        let below = if whole { 0.0 } else { 36.0 };
        let most = ((view.w - 2.0 * gap.0) as i32, (view.h - 2.0 * gap.1 - below) as i32);
        let l = layout(&mut ui.c.fonts, &d, &feed, k, (most.0.max(20), most.1.max(20)), &mut e.keep).ok()?;
        let size = (l.size.0 as f32, l.size.1 as f32);
        let along = |total: f32, own: f32, gap: f32, at: f32| {
            let gap = if d.stuck && (at <= 0.0 || at >= 1.0) { 0.0 } else { gap };
            gap + at * (total - own - 2.0 * gap).max(0.0)
        };
        let at = (
            (view.x + along(view.w, size.0, gap.0, d.at.0)).round(),
            (view.y + along(view.h, size.1, gap.1, d.at.1)).round(),
        );
        (e.osd, e.scale) = (Rect::new(at.0, at.1, size.0, size.1), l.scale);
        e.areas = l.areas.iter().map(|a| a.map(|a| Rect::new(a.x + at.0, a.y + at.1, a.w, a.h))).collect();
        e.settle();
        let hole = e.dragged();
        let paint_all = |ui: &mut Ui| {
            let Some(rt) = ui.c.rt().and_then(|rt| rt.cast::<ID2D1RenderTarget>().ok()) else { return };
            let lift = |i: usize| match (e.shown.get(i).copied().flatten(), e.areas.get(i).copied().flatten()) {
                (Some(s), Some(a)) => (s.x - a.x, s.y - a.y, if hole == Some(i) { 0.22 } else { 1.0 }),
                _ => (0.0, 0.0, 1.0),
            };
            let _ = paint(&rt, &l, at, Some(&lift));
        };
        ui.inside(view, paint_all);
        self.handles(ui, &d);
        // Lo que ocupa de verdad, aunque aquí se vea encogido.
        let want = windows * d.size / 100.0 / l.scale;
        // Lo que no cabe en la pantalla, el overlay lo encoge.
        let real = want.min(sw / size.0).min(sh / size.1);
        let cover = size.0 * real * size.1 * real / (sw * sh) * 100.0;
        let mut note = format!("Tapa el {cover:.1} % de tu pantalla").replace('.', ",");
        let shrunk = l.scale / (k * d.size / 100.0);
        if real < want {
            note.push_str(" · no cabe a ese tamaño: saldrá más pequeño");
        } else if shrunk < 0.98 {
            note.push_str(&format!(" · aquí se ve al {:.0} %", shrunk * 100.0));
        }
        if example {
            note.push_str(" · FPS de ejemplo hasta abrir un juego");
        } else if d.charts().any(|m| m == "Performance.Frametime") {
            note.push_str(" · ritmo de fotogramas de ejemplo");
        }
        let note = ui.c.cut(&note, 14.0, 400, r.w);
        ui.text(r.x, r.bottom() - 3.0, &note, 14.0, 400, SOFT);
        Some(l)
    }

    /// Marcos, mandos y zonas de pulsación sobre el panel.
    fn handles(&mut self, ui: &mut Ui, d: &Design) {
        let (view, osd) = (self.editor.view, self.editor.osd);
        let e = &self.editor;
        let grab = e.grab.as_ref().filter(|g| g.moving);
        let busy = grab.is_some_and(|g| matches!(g.load, Load::Piece(_) | Load::New(..)));
        ui.inside(view, |ui| {
            let t = ui.tap(osd, 18.0, Act::Osd);
            let radius = (d.radius * e.scale).min(osd.h / 2.0);
            let chosen = e.draft.chosen;
            if chosen.is_none() || busy {
                ui.c.stroke(osd.inset(-3.0), radius + 3.0, 2.0, INK);
            } else if t.hover {
                ui.c.stroke(osd.inset(-3.0), radius + 3.0, 1.5, INK.fade(0.4));
            }
            for (i, a) in e.shown.iter().enumerate() {
                let Some(a) = a else { continue };
                // Las líneas finas necesitan una zona más cómoda.
                let b = Rect::new(a.x, a.y - (14.0 - a.h).max(0.0) / 2.0, a.w.max(10.0), a.h.max(14.0)).inset(-3.0);
                let t = ui.tap(b, 5.0, Act::Piece(i));
                if e.dragged() == Some(i) {
                    ui.c.stroke(b, 6.0, 1.5, INK.fade(0.6));
                } else if chosen == Some(i) {
                    ui.c.stroke(b, 6.0, 2.0, INK);
                } else if t.hover && !busy {
                    ui.c.stroke(b, 6.0, 1.5, INK.fade(0.45));
                }
            }
            if busy {
                return;
            }
            // Guías al quedar centrado.
            if grab.is_some_and(|g| matches!(g.load, Load::Panel(_))) {
                if d.at.0 == 0.5 {
                    ui.c.fill(Rect::new(view.x + view.w / 2.0, view.y, 1.0, view.h), 0.0, ACCENT);
                }
                if d.at.1 == 0.5 {
                    ui.c.fill(Rect::new(view.x, view.y + view.h / 2.0, view.w, 1.0), 0.0, ACCENT);
                }
            }
            if !d.strip {
                let x = if d.at.0 > 0.6 { osd.x - 3.0 } else { osd.right() + 3.0 };
                let h = 44f32.min(osd.h * 0.7);
                let bar = Rect::new(x - 3.0, osd.y + (osd.h - h) / 2.0, 6.0, h);
                let t = ui.tap(Rect::new(x - 9.0, osd.y, 18.0, osd.h), 6.0, Act::Grip);
                ui.c.fill(bar.inset(-1.0), 4.0, Color(0, 0.35));
                ui.c.fill(bar, 3.0, if t.hover { ACCENT } else { INK });
            }
            let x = (osd.x + osd.w / 2.0 - 46.0).clamp(view.x + 4.0, view.right() - 96.0);
            let y = if osd.bottom() + 42.0 < view.bottom() { osd.bottom() + 10.0 } else { osd.y - 40.0 };
            let b = Rect::new(x, y.max(view.y + 4.0), 92.0, 30.0);
            let t = ui.tap(b, 15.0, Act::Mover);
            ui.c.fill(b, 15.0, if t.hover { Color(0xffffff, 1.0) } else { INK });
            const CROSS: &[Line] = &[
                &[(10.0, 3.0), (10.0, 17.0)],
                &[(3.0, 10.0), (17.0, 10.0)],
                &[(8.0, 5.0), (10.0, 3.0), (12.0, 5.0)],
                &[(8.0, 15.0), (10.0, 17.0), (12.0, 15.0)],
                &[(5.0, 8.0), (3.0, 10.0), (5.0, 12.0)],
                &[(15.0, 8.0), (17.0, 10.0), (15.0, 12.0)],
            ];
            ui.c.sketch((b.x + 10.0, b.y + 6.5), 0.85, CROSS, 1.5, BACK);
            ui.text(b.x + 33.0, b.y + 20.0, "Mover", 14.0, 550, BACK);
        });
    }

    /// Lo que se lleva con el ratón, por encima de todo.
    fn ghost(&self, ui: &mut Ui, l: &Layout) {
        let Some(g) = self.editor.grab.as_ref().filter(|g| g.moving) else { return };
        let plate = Color(0x1a1e25, 0.97);
        match g.load {
            Load::Piece(i) => {
                let Some(a) = self.editor.areas.get(i).copied().flatten() else { return };
                let at = (g.now.0 - g.held.0, g.now.1 - g.held.1);
                let r = Rect::new(at.0, at.1, a.w, a.h).inset(-8.0);
                ui.c.fill(Rect { y: r.y + 5.0, ..r }.inset(-3.0), 12.0, Color(0, 0.3));
                ui.c.fill(r, 9.0, plate);
                if let Some(rt) = ui.c.rt().and_then(|rt| rt.cast::<ID2D1RenderTarget>().ok()) {
                    let _ = paint_piece(&rt, l, i, at);
                }
            }
            Load::New(i, _) => {
                let name = STOCK[i].0;
                let w = ui.c.width(name, 15.0, 500) + 32.0;
                let r = Rect::new(g.now.0 - 24.0, g.now.1 - 20.0, w, 40.0);
                ui.c.fill(Rect { y: r.y + 5.0, ..r }.inset(-3.0), 15.0, Color(0, 0.3));
                ui.c.fill(r, 12.0, plate);
                ui.text(r.x + 16.0, r.y + 25.0, name, 15.0, 500, INK);
            }
            _ => {}
        }
    }

    /// Cambia el orden de las piezas y hace que las demás se aparten. `f` recibe el diseño y dónde se
    /// ve cada pieza: las dos listas deben cambiar igual.
    fn rearrange(&mut self, f: impl FnOnce(&mut Draft, &mut Vec<Option<Rect>>)) {
        let e = &mut self.editor;
        let n = e.draft.design().map_or(0, |d| d.pieces.len());
        let mut from = std::mem::take(&mut e.shown);
        from.resize(n, None);
        f(&mut e.draft, &mut from);
        e.shown = from.clone();
        (e.from, e.moved) = (from, (!e.still).then(Instant::now));
    }

    fn place(&mut self, at: usize, p: Piece) {
        self.rearrange(|d, seen| {
            seen.insert(at.min(seen.len()), None);
            d.insert(at, p);
        });
    }

    fn take(&mut self, i: usize) {
        self.rearrange(|d, seen| {
            if d.remove(i).is_some() {
                seen.remove(i);
            }
        });
    }

    fn shift(&mut self, from: usize, to: usize) {
        self.rearrange(|d, seen| {
            let a = seen.remove(from);
            seen.insert(to.min(seen.len()), a);
            d.shift(from, to);
        });
    }

    /// Añade una pieza de las que se ofrecen, tras la elegida.
    pub fn add(&mut self, i: usize) {
        let Some(d) = self.editor.draft.design() else { return };
        let at = self.editor.draft.chosen.map_or(d.pieces.len(), |c| c + 1);
        self.place(at, stock(i));
        self.changed();
        self.save();
    }

    /// Sube o baja la pieza elegida.
    pub fn nudge(&mut self, down: bool) {
        let e = &self.editor.draft;
        let (Some(i), Some(d)) = (e.chosen, e.design()) else { return };
        let to = if down { i + 1 } else { i.wrapping_sub(1) };
        if to < d.pieces.len() {
            self.shift(i, to);
            self.save();
        }
    }

    pub fn duplicate(&mut self) {
        if let (Some(i), Some(p)) = (self.editor.draft.chosen, self.editor.draft.piece().cloned()) {
            self.place(i + 1, p);
            self.save();
        }
    }

    pub fn discard(&mut self) {
        if let Some(i) = self.editor.draft.chosen {
            self.take(i);
            self.changed();
            self.save();
            self.say("Pieza quitada. Ctrl+Z la devuelve");
        }
    }

    /// Mueve el panel con las flechas.
    pub fn push(&mut self, dx: f32, dy: f32) {
        if let Some(d) = self.editor.draft.design_mut() {
            d.at = ((d.at.0 + dx).clamp(0.0, 1.0), (d.at.1 + dy).clamp(0.0, 1.0));
        }
        self.save();
    }

    /// Lo elegido es otra cosa: sus opciones empiezan desde arriba.
    pub fn changed(&mut self) {
        (self.scroll, self.editor.open) = (0.0, None);
        self.wish();
        self.observe();
    }

    /// Se ha pulsado el botón del ratón.
    pub fn press(&mut self, a: Option<&Act>, p: (f32, f32)) {
        if !matches!(a, Some(Act::Type(_))) {
            self.finish(true);
        }
        let Some(d) = self.editor.draft.design() else { return };
        let load = match a {
            Some(Act::Piece(i)) => Load::Piece(*i),
            Some(Act::Stock(i)) => Load::New(*i, None),
            Some(Act::Osd | Act::Mover) => Load::Panel(d.at),
            Some(Act::Grip) => Load::Width(d.width, self.editor.scale),
            _ => return,
        };
        let held = match load {
            Load::Piece(i) => {
                self.editor.areas.get(i).copied().flatten().map_or((0.0, 0.0), |a| (p.0 - a.x, p.1 - a.y))
            }
            _ => (0.0, 0.0),
        };
        self.editor.grab = Some(Grab { load, start: p, now: p, held, moving: false });
    }

    /// El ratón se mueve con el botón pulsado. Devuelve si hay algo que volver a dibujar.
    pub fn drag(&mut self, p: (f32, f32)) -> bool {
        let Some(mut g) = self.editor.grab.take() else { return false };
        g.now = p;
        let gone = (p.0 - g.start.0, p.1 - g.start.1);
        if !g.moving {
            // El panel y su ancho responden al primer punto; una pieza espera, para no moverla sin querer.
            let slack = if matches!(g.load, Load::Panel(_) | Load::Width(..)) { 2.0 } else { SLACK };
            if gone.0.hypot(gone.1) < slack {
                self.editor.grab = Some(g);
                return false;
            }
            g.moving = true;
            let chosen = if let Load::Piece(i) = g.load { Some(i) } else { None };
            if self.editor.draft.chosen != chosen {
                self.editor.draft.chosen = chosen;
                self.changed();
            }
        }
        let e = &mut self.editor;
        let (view, osd, gap) = (e.view, e.osd, e.margin());
        let over = osd.inset(-36.0).has(p);
        match &mut g.load {
            Load::Panel(from) => {
                let free = ((view.w - osd.w - 2.0 * gap.0).max(1.0), (view.h - osd.h - 2.0 * gap.1).max(1.0));
                if let Some(d) = e.draft.design_mut() {
                    d.at = (snap(from.0 + gone.0 / free.0, free.0), snap(from.1 + gone.1 / free.1, free.1));
                }
            }
            Load::Width(from, scale) => {
                if let Some(d) = e.draft.design_mut() {
                    let side = if d.at.0 > 0.6 { -1.0 } else { 1.0 };
                    let both = if d.at.0 > 0.2 && d.at.0 <= 0.6 { 2.0 } else { 1.0 };
                    let w = *from + gone.0 * side * both / *scale;
                    d.width = ((w / 2.0).round() * 2.0).clamp(120.0, 560.0);
                }
            }
            Load::Piece(me) => {
                if over && let Some(to) = e.slot(Some(*me), p).filter(|to| to != me) {
                    let from = std::mem::replace(me, to);
                    self.shift(from, to);
                }
            }
            Load::New(kind, me) => {
                let (kind, was) = (*kind, *me);
                *me = if over { e.slot(was, p) } else { None };
                match (was, *me) {
                    (Some(a), Some(b)) if a != b => self.shift(a, b),
                    (None, Some(b)) => {
                        self.place(b, stock(kind));
                        self.changed();
                    }
                    (Some(a), None) => {
                        self.take(a);
                        self.changed();
                    }
                    _ => {}
                }
            }
        }
        self.editor.grab = Some(g);
        true
    }

    /// Se suelta el botón. Devuelve si era un arrastre; si no, es una pulsación normal.
    pub fn drop(&mut self, p: (f32, f32)) -> bool {
        let Some(g) = self.editor.grab.take().filter(|g| g.moving) else { return false };
        match g.load {
            Load::Piece(_) if self.editor.palette.has(p) => self.discard(),
            _ => self.save(),
        }
        true
    }

    /// Deja lo que se estuviera arrastrando como estaba. Devuelve si había algo.
    pub fn cancel(&mut self) -> bool {
        let moving = self.editor.grab.take().is_some_and(|g| g.moving);
        let sliding = self.editor.sliding.take().is_some();
        if moving || sliding {
            self.editor.draft.revert();
            self.editor.still_now();
            self.wish();
        }
        moving || sliding
    }
}

impl Editor {
    /// ¿Hay algo moviéndose?
    pub fn moving(&self) -> bool {
        self.moved.is_some()
    }

    pub fn dragging(&self) -> bool {
        self.grab.as_ref().is_some_and(|g| g.moving)
    }

    /// Pieza que se está arrastrando: en su sitio solo queda el hueco.
    fn dragged(&self) -> Option<usize> {
        match self.grab.as_ref().filter(|g| g.moving)?.load {
            Load::Piece(i) => Some(i),
            Load::New(_, i) => i,
            _ => None,
        }
    }

    /// Separación con los bordes. De cerca, la justa para que quepan los mandos.
    fn margin(&self) -> (f32, f32) {
        if self.whole {
            let v = 16.0 * self.screen.2 * self.view.w / self.screen.0;
            (v, v)
        } else {
            (24.0, 24.0)
        }
    }

    fn slot(&self, me: Option<usize>, p: (f32, f32)) -> Option<usize> {
        let d = self.draft.design()?;
        Some(slot(
            &self.areas,
            |i| d.pieces.get(i).is_some_and(|p| if d.strip { p.below } else { p.half }),
            d.strip,
            me,
            p,
        ))
    }

    /// Todo a su sitio, sin movimiento.
    pub fn still_now(&mut self) {
        self.moved = None;
    }

    /// Dónde se ve cada pieza en este instante.
    fn settle(&mut self) {
        let t = self.moved.map_or(1.0, |m| m.elapsed().as_secs_f32() / SLIP.as_secs_f32()).min(1.0);
        if t >= 1.0 {
            self.moved = None;
            self.shown.clone_from(&self.areas);
            return;
        }
        // Sale rápido y frena al llegar.
        let ease = 1.0 - (1.0 - t).powi(4);
        let one = |(i, a): (usize, &Option<Rect>)| {
            let (to, from) = ((*a)?, self.from.get(i).copied().flatten().or(*a)?);
            let mix = |a: f32, b: f32| a + (b - a) * ease;
            Some(Rect { x: mix(from.x, to.x), y: mix(from.y, to.y), ..to })
        };
        self.shown = self.areas.iter().enumerate().map(one).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use framelay_osd::METRICS;

    #[test]
    fn only_what_needs_a_game_has_an_example() {
        for m in METRICS.iter().flat_map(|g| g.1) {
            assert_eq!(sample(m.id).is_some(), m.id.starts_with("Performance."), "{}", m.id);
        }
        let needs = ["Performance.FPS", "GPU.Power"].map(str::to_owned);
        let (rows, example) = preview(&[], &needs);
        assert_eq!((rows.len(), example), (1, true), "lo de este equipo nunca se inventa");
        assert!(!preview(&[], &needs[1..]).1);
    }

    #[test]
    fn a_piece_falls_where_it_is_dropped() {
        let r = |x, y, w, h| Some(Rect::new(x, y, w, h));
        // Una línea entera, dos medias, una oculta y otra entera.
        let areas = [r(0., 0., 200., 40.), r(0., 50., 95., 20.), r(105., 50., 95., 20.), None, r(0., 80., 200., 20.)];
        let at = |me, p| slot(&areas, |i| i == 1 || i == 2, false, me, p);
        assert_eq!((at(None, (50., 5.)), at(None, (50., 30.))), (0, 1));
        assert_eq!((at(None, (20., 60.)), at(None, (80., 60.)), at(None, (190., 60.))), (1, 2, 4));
        assert_eq!(at(None, (10., 500.)), 5);
        // Sin contarse a sí misma, la primera puede acabar la última.
        assert_eq!((at(Some(0), (10., 500.)), at(Some(0), (10., 5.))), (4, 0));
        let strip = [r(0., 0., 50., 20.), r(60., 0., 50., 20.)];
        assert_eq!(slot(&strip, |_| false, true, None, (70., 90.)), 1);
        // Una tira con dos piezas debajo: cada línea se ordena por su lado.
        let two = [r(0., 0., 50., 20.), r(60., 0., 50., 20.), r(0., 30., 110., 20.), r(0., 60., 110., 20.)];
        let at = |p| slot(&two, |i| i > 1, true, None, p);
        assert_eq!((at((5., 5.)), at((70., 5.)), at((5., 32.)), at((5., 55.)), at((5., 99.))), (0, 1, 2, 3, 4));
    }

    #[test]
    fn it_sticks_to_the_edges_and_the_centre() {
        assert_eq!((snap(0.49, 500.0), snap(0.4, 500.0), snap(1.3, 500.0), snap(0.01, 500.0)), (0.5, 0.4, 1.0, 0.0));
    }

    #[test]
    fn every_kind_of_piece_is_offered() {
        for (i, s) in STOCK.iter().enumerate() {
            assert_eq!(title(&stock(i)), s.0);
        }
    }
}
