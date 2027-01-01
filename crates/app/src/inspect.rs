//! Opciones de la pieza elegida o del panel, y qué cambia cada una.

use crate::{
    app::{App, Ask},
    canvas::*,
    config::GLOBAL,
    draft::{NAME, Sheet},
    editor::title,
    ui::*,
};
use framelay_osd::{Design, Kind, METRICS, Metric, PRESETS, Piece, Plot, WHITE, fills, mate, metric, total};
use serde_json::json;

const COLORS: [u32; 8] = [WHITE, 0xa2a7b2, 0xff6a45, 0xffc24b, 0x5fd39a, 0x6fb1ff, 0xb79bff, 0xff7fb0];
const BACKS: [u32; 5] = [0x08090b, 0x1b1f27, 0x101c32, 0x2a1512, 0x10261d];
const GAP: f32 = 24.0;

/// Una barra: mínimo, máximo, paso, valor y unidad.
type Span = (f32, f32, f32, f32, &'static str);

/// Texto que se está escribiendo.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub field: Field,
    pub text: String,
    /// Dónde está el cursor, en letras.
    at: usize,
    /// Todo marcado: lo siguiente que se escriba lo sustituye.
    all: bool,
}

pub enum Move {
    Left,
    Right,
    Home,
    End,
}

impl Entry {
    fn new(field: Field, text: String) -> Self {
        Self { field, at: text.chars().count(), all: !text.is_empty() && field != Field::Message, text }
    }

    pub fn at(&self) -> usize {
        self.at
    }

    pub fn marked(&self) -> bool {
        self.all
    }

    fn byte(&self, at: usize) -> usize {
        self.text.char_indices().nth(at).map_or(self.text.len(), |c| c.0)
    }

    fn insert(&mut self, s: &str) {
        self.clear();
        let long = self.field == Field::Message;
        let most = if self.field == Field::Name {
            NAME
        } else if long {
            2000
        } else {
            40
        };
        for c in s.chars().filter(|c| !c.is_control() || long && *c == '\n') {
            if self.text.chars().count() < most {
                let i = self.byte(self.at);
                self.text.insert(i, c);
                self.at += 1;
            }
        }
    }

    /// Borra lo marcado. Devuelve si lo había.
    fn clear(&mut self) -> bool {
        let all = std::mem::take(&mut self.all);
        if all {
            self.text.clear();
            self.at = 0;
        }
        all
    }

    fn erase(&mut self, forward: bool) {
        if self.clear() {
            return;
        }
        let i = if forward { self.at } else { self.at.wrapping_sub(1) };
        if i < self.text.chars().count() {
            let b = self.byte(i);
            self.text.remove(b);
            self.at = i;
        }
    }

    fn step(&mut self, m: Move) {
        let n = self.text.chars().count();
        let all = std::mem::take(&mut self.all);
        self.at = match m {
            Move::Left if !all => self.at.saturating_sub(1),
            Move::Right if !all => (self.at + 1).min(n),
            Move::Left | Move::Home => 0,
            Move::Right | Move::End => n,
        };
    }
}

/// Desde dónde tiene sentido avisar: mínimo, máximo, paso, valor de partida y unidad.
fn alerts(m: &str, gigas: Option<f32>) -> Option<Span> {
    let known = metric(m)?;
    Some(match m {
        _ if known.low => (10.0, 240.0, 5.0, 60.0, "FPS"),
        _ if m.starts_with("Performance.") => (2.0, 100.0, 1.0, 33.0, "ms"),
        _ if total(m).is_some() => {
            let all = gigas.unwrap_or(16.0).max(2.0);
            (1.0, all.round(), 0.5, (all * 1.8).round() / 2.0, "GB")
        }
        _ if m.ends_with(".Power") || m.contains(".Power.") => (10.0, 600.0, 5.0, 250.0, "W"),
        _ if known.top > 0.0 => (10.0, known.top, 1.0, 90.0, if m.contains("Temperature") { "°C" } else { "%" }),
        // De un reloj, un ventilador o un disco no se puede decir qué es demasiado.
        _ => return None,
    })
}

/// Lo que se repite en la columna: dónde se está y cuánto hay de ancho.
struct Form<'a, 'b> {
    ui: &'a mut Ui<'b>,
    x: f32,
    y: f32,
    w: f32,
}

impl Form<'_, '_> {
    fn title(&mut self, s: &str) {
        self.ui.heading(self.x, self.y, s);
        self.y += 26.0;
    }

    fn note(&mut self, s: &str, c: Color) {
        self.y -= GAP - 8.0;
        self.y += self.ui.c.paragraph((self.x, self.y, self.w), s, 14.0, 400, c) + GAP;
    }

    fn switch(&mut self, label: &str, on: bool, act: Act) {
        self.ui.heading(self.x, self.y, label);
        self.ui.switch(self.x + self.w, self.y + 9.0, on, act);
        self.y += 18.0 + GAP;
    }

    fn chips(&mut self, items: Vec<(String, bool, Act)>) {
        self.y += self.ui.chips((self.x, self.y), self.w, items) + GAP;
    }

    /// Lo elegido, con una flecha: al pulsarlo se despliegan las demás opciones.
    fn expander(&mut self, text: &str, open: bool, act: Act) {
        let r = Rect::new(self.x, self.y, self.w, 38.0);
        let t = self.ui.tap(r, 12.0, act);
        self.ui.c.fill(r, 12.0, if t.hover { FILL.fade(2.0) } else { FILL });
        let text = self.ui.c.cut(text, 15.0, 450, r.w - 50.0);
        self.ui.text(r.x + 13.0, r.y + 24.5, &text, 15.0, 450, INK);
        let (x, y, d) = (r.right() - 20.0, r.y + 19.0, if open { -2.5 } else { 2.5 });
        self.ui.c.lines(&[(x - 5.0, y - d), (x, y + d), (x + 5.0, y - d)], 1.6, SOFT);
        self.y += 38.0 + GAP;
    }

    fn segments(&mut self, name: &str, items: Vec<(&str, bool, Act)>) {
        self.title(name);
        self.ui.segments(self.x, self.y, items);
        self.y += CHIP + GAP;
    }

    fn slider(&mut self, a: &App, s: Slider, name: &str) {
        let Some((lo, hi, step, v, unit)) = a.span(s) else { return };
        self.ui.heading(self.x, self.y, name);
        let n = if step < 1.0 { format!("{v:.1}").replace('.', ",") } else { format!("{v:.0}") };
        self.ui.right(self.x + self.w, self.y + 14.0, &format!("{n} {unit}"), 15.0, 400, SOFT);
        self.ui.slider(Rect::new(self.x, self.y + 22.0, self.w, 28.0), (v - lo) / (hi - lo).max(0.1), s);
        self.y += 50.0 + GAP - 8.0;
    }

    fn colors(&mut self, name: &str, list: &[u32], now: u32, set: impl Fn(u32) -> Set) {
        self.title(name);
        let mut x = self.x + 14.0;
        let y = self.y + 14.0;
        let mut dot = |ui: &mut Ui, c: Option<u32>, on: bool, act: Act| {
            let t = ui.tap(Rect::new(x - 16.0, y - 16.0, 32.0, 32.0), 16.0, act);
            let r = if t.down { 12.0 } else { 13.0 };
            ui.c.disc((x, y), r, Color(c.unwrap_or(0x2a2e36), 1.0));
            ui.c.stroke(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, 1.0, Color(0xffffff, 0.25));
            if on {
                ui.c.stroke(Rect::new(x - 16.5, y - 16.5, 33.0, 33.0), 16.5, 2.0, INK);
            }
            if c.is_none() {
                ui.c.lines(&[(x - 5.0, y), (x + 5.0, y)], 1.6, INK);
                ui.c.lines(&[(x, y - 5.0), (x, y + 5.0)], 1.6, INK);
            }
            x += 33.0;
        };
        for c in list {
            dot(self.ui, Some(*c), *c == now, Act::Set(set(*c)));
        }
        let own = !list.contains(&now);
        dot(self.ui, own.then_some(now), own, Act::Do(Do::Color));
        self.y += 28.0 + GAP;
    }

    fn field(&mut self, e: Option<&Entry>, field: Field, name: &str, text: &str, hint: &str) {
        self.title(name);
        let r = Rect::new(self.x, self.y, self.w, 38.0);
        let t = self.ui.tap(r, 12.0, Act::Type(field));
        self.ui.c.fill(r, 12.0, if t.hover { FILL.fade(1.6) } else { FILL });
        let (x, base) = (r.x + 13.0, r.y + 24.5);
        self.y += 38.0 + GAP;
        let Some(e) = e.filter(|e| e.field == field) else {
            let (s, c) = if text.is_empty() { (hint, SOFT.fade(0.8)) } else { (text, INK) };
            let s = self.ui.c.cut(s, 15.0, 450, r.w - 26.0);
            self.ui.text(x, base, &s, 15.0, 450, c);
            return;
        };
        self.ui.c.stroke(r, 12.0, 1.5, INK);
        let before = e.text[..e.byte(e.at)].to_owned();
        let to = self.ui.c.width(&before, 15.0, 450);
        // Si no cabe, se ve el trozo del cursor.
        let shift = (to - (r.w - 28.0)).max(0.0);
        let e = e.clone();
        self.ui.inside(r.inset(4.0), |ui| {
            if e.all {
                let w = ui.c.width(&e.text, 15.0, 450);
                ui.c.fill(Rect::new(x - 2.0, r.y + 9.0, w + 4.0, 21.0), 3.0, INK.fade(0.25));
            }
            ui.text(x - shift, base, &e.text, 15.0, 450, INK);
            if e.text.is_empty() {
                ui.text(x, base, hint, 15.0, 450, SOFT.fade(0.6));
            }
            if !e.all {
                ui.c.fill(Rect::new(x - shift + to, r.y + 10.0, 1.5, 19.0), 0.0, INK);
            }
        });
    }
}

impl App {
    fn gigas(&self, m: &str) -> Option<f32> {
        let all = total(m)?;
        let r = self.rows.iter().find(|r| r.request == all)?;
        Some((r.number()? / 1024f64.powi(3)) as f32)
    }

    /// Límites y valor de una barra. Nada si ahora no tiene sentido.
    pub fn span(&self, s: Slider) -> Option<Span> {
        let d = self.editor.draft.design()?;
        let p = self.editor.draft.piece();
        Some(match s {
            // Más taparía el juego. Lo escrito a mano en el archivo se respeta.
            Slider::Size => (50.0, d.size.max(250.0), 5.0, d.size, "%"),
            Slider::Width => (120.0, 560.0, 2.0, d.width, "px"),
            Slider::Opacity => (0.0, 100.0, 1.0, d.opacity, "%"),
            Slider::Gap => (0.0, 30.0, 1.0, d.gap, "px"),
            Slider::Padding => (0.0, 40.0, 1.0, d.padding, "px"),
            Slider::Radius => (0.0, 40.0, 1.0, d.radius, "px"),
            Slider::PieceSize => (60.0, 220.0, 5.0, p?.size, "%"),
            Slider::Height if p?.kind == Kind::Sep => (1.0, 60.0, 1.0, p?.height, "px"),
            Slider::Height => (16.0, 160.0, 2.0, p?.height, "px"),
            Slider::Plate => (0.0, 100.0, 1.0, p?.plate, "%"),
            Slider::Alert => {
                let (lo, hi, step, _, unit) = alerts(&p?.metric, self.gigas(&p?.metric))?;
                (lo, hi.max(p?.alert?), step, p?.alert?, unit)
            }
        })
    }

    fn slide(&mut self, s: Slider, v: f32) {
        let Some((lo, hi, step, ..)) = self.span(s) else { return };
        let v = ((v / step).round() * step).clamp(lo, hi);
        let draft = &mut self.editor.draft;
        let piece = matches!(s, Slider::PieceSize | Slider::Height | Slider::Alert | Slider::Plate);
        if piece && let Some(p) = draft.piece_mut() {
            match s {
                Slider::PieceSize => p.size = v,
                Slider::Height => p.height = v,
                Slider::Plate => p.plate = v,
                _ => p.alert = Some(v),
            }
        } else if let Some(d) = draft.design_mut() {
            match s {
                Slider::Size => d.size = v,
                Slider::Width => d.width = v,
                Slider::Opacity => d.opacity = v,
                Slider::Gap => d.gap = v,
                Slider::Padding => d.padding = v,
                _ => d.radius = v,
            }
        }
    }

    /// `x` de 0 a 1 a lo largo de la barra.
    pub fn slide_to(&mut self, s: Slider, x: f32) {
        self.editor.sliding = Some(s);
        if let Some((lo, hi, ..)) = self.span(s) {
            self.slide(s, lo + (hi - lo) * x.clamp(0.0, 1.0));
        }
    }

    /// Se guarda al soltar, no a cada paso.
    pub fn slide_end(&mut self) {
        if self.editor.sliding.take().is_some() {
            self.save();
        }
    }

    pub fn step(&mut self, s: Slider, by: f32) {
        if let Some((_, _, step, v, _)) = self.span(s) {
            self.slide(s, v + by * step);
            self.save();
        }
    }

    pub fn set(&mut self, s: Set) {
        let d = &mut self.editor.draft;
        let limit = d.piece().and_then(|p| Some((p.metric.clone(), p.alert?)));
        match s {
            Set::Alert => {
                let m = d.piece().map(|p| p.metric.clone()).unwrap_or_default();
                let start = alerts(&m, self.gigas(&m)).map(|a| a.3);
                if let Some(p) = self.editor.draft.piece_mut() {
                    p.alert = if limit.is_some() { None } else { start };
                }
            }
            Set::Strip(_) | Set::Place(..) | Set::Back(_) | Set::Border | Set::Shadow | Set::Stuck | Set::Fade => {
                let Some(d) = d.design_mut() else { return };
                match s {
                    Set::Strip(v) => d.strip = v,
                    Set::Place(x, y) => d.at = (x, y),
                    Set::Back(c) => d.background = c,
                    Set::Border => d.border = !d.border,
                    Set::Stuck => d.stuck = !d.stuck,
                    Set::Fade => d.fade = !d.fade,
                    _ => d.shadow = !d.shadow,
                }
            }
            _ => {
                let Some(p) = d.piece_mut() else { return };
                match s {
                    Set::Color(c) => p.color = c,
                    Set::Half(v) => p.half = v,
                    Set::Plot(v) => p.plot = v,
                    Set::Guide(v) => p.guide = v,
                    Set::Bar => p.bar = !p.bar,
                    Set::Head => p.head = !p.head,
                    Set::Only => p.only = !p.only,
                    Set::Logo => p.logo = !p.logo,
                    Set::Mate => p.mate = !p.mate,
                    Set::Trail => p.trail = !p.trail,
                    Set::Tint => p.tint = !p.tint,
                    Set::Below => p.below = !p.below,
                    _ => p.line = !p.line,
                }
            }
        }
        self.save();
    }

    /// Un dato pulsado en la lista desplegada: el principal se cambia; los demás se ponen o se quitan.
    pub fn pick(&mut self, m: &'static str) {
        let open = self.editor.open;
        let Some(p) = self.editor.draft.piece_mut() else { return };
        if open == Some(Pick::Main) {
            if p.metric != m {
                (p.metric, p.alert) = (m.into(), None);
                p.more.retain(|x| x != m);
            }
            self.editor.open = None;
        } else if let Some(i) = p.more.iter().position(|x| x == m) {
            p.more.remove(i);
        } else if p.more.len() < p.kind.room() {
            p.more.push(m.into());
        }
        self.wish();
        self.observe();
        self.save();
    }

    pub fn order(&mut self, d: Do) -> Ask {
        let draft = &mut self.editor.draft;
        match d {
            Do::Undo | Do::Redo => {
                if draft.undo(d == Do::Redo) {
                    self.editor.still_now();
                    self.changed();
                    self.store();
                }
            }
            Do::Up => self.nudge(false),
            Do::Down => self.nudge(true),
            Do::Duplicate => self.duplicate(),
            Do::Remove => self.discard(),
            Do::New => {
                let open = !self.editor.gallery;
                self.browse(open);
            }
            Do::CopySheet => {
                if let Some(s) = draft.sheets.get(draft.tab).cloned() {
                    self.add_sheet(&s.name, s.design);
                }
            }
            Do::RemoveSheet if draft.sheets.len() > 1 => {
                draft.sheets.remove(draft.tab);
                draft.tab = draft.tab.saturating_sub(1);
                draft.chosen = None;
                self.changed();
                self.save();
                self.say("Diseño borrado. Ctrl+Z lo devuelve");
            }
            Do::RemoveSheet => {}
            Do::Factory => {
                let base = self.base();
                let draft = &mut self.editor.draft;
                if let Some(s) = draft.sheets.get_mut(draft.tab)
                    && let Some(d) = original(&s.name).and_then(|n| Design::read(&json!(n), &base))
                {
                    s.design = d;
                    draft.chosen = None;
                    self.changed();
                    self.save();
                    self.say("Diseño original. Ctrl+Z recupera el tuyo");
                }
            }
            Do::Share => {
                if let Some(s) = draft.sheets.get(draft.tab) {
                    let code = s.design.code(&s.name);
                    self.say("Código copiado. Pégalo donde quieras para compartir el diseño");
                    return Ask::Copy(code);
                }
            }
            Do::Paste => return Ask::Paste,
            Do::Color => {
                let now = draft.piece().map(|p| p.color).or(draft.design().map(|d| d.background));
                return Ask::Color(now.unwrap_or_default());
            }
        }
        Ask::Nothing
    }

    pub fn add_sheet(&mut self, name: &str, design: Design) {
        let draft = &mut self.editor.draft;
        let name = draft.free_name(name, None);
        draft.sheets.push(Sheet { name, design });
        (draft.tab, draft.chosen) = (draft.sheets.len() - 1, None);
        self.changed();
        self.save();
    }

    /// Color elegido en el diálogo de Windows.
    pub fn colored(&mut self, c: u32) {
        let piece = self.editor.draft.piece().is_some();
        self.set(if piece { Set::Color(c) } else { Set::Back(c) });
    }

    /// Texto del portapapeles: para lo que se está escribiendo o, si no, un diseño de otra persona.
    pub fn paste(&mut self, s: &str) {
        if self.editor.entry.is_some() {
            return self.write(|e| e.insert(s));
        }
        match Design::from_code(s) {
            Some((name, d)) => {
                self.add_sheet(&name, d);
                self.say("Diseño añadido");
            }
            None => self.say("Lo copiado no es un diseño de Framelay. Cópialo entero, desde «FL1.»"),
        }
    }

    /// Empieza a escribir en un campo.
    pub fn begin(&mut self, f: Field) {
        if self.editor.entry.as_ref().is_some_and(|e| e.field == f) {
            // Una segunda pulsación quita la marca y deja el cursor al final.
            return self.write(|e| e.step(Move::End));
        }
        let d = &self.editor.draft;
        let text = match f {
            Field::Name => d.sheets.get(d.tab).map(|s| s.name.clone()),
            Field::Label => d.piece().map(|p| p.label.clone()),
            Field::Title => d.piece().map(|p| p.text.clone()),
            Field::Message => Some(self.mail.text.clone()),
            Field::Who => Some(self.mail.name.clone()),
        };
        self.editor.entry = text.map(|t| Entry::new(f, t));
    }

    fn write(&mut self, f: impl FnOnce(&mut Entry)) {
        let Some(e) = &mut self.editor.entry else { return };
        f(e);
        // Se ve en el panel mientras se escribe.
        let (field, text) = (e.field, e.text.clone());
        if let Some(p) = self.editor.draft.piece_mut() {
            match field {
                Field::Label => p.label = text,
                Field::Title => p.text = text,
                Field::Name | Field::Message | Field::Who => {}
            }
        }
    }

    pub fn typed(&mut self, s: &str) {
        self.write(|e| e.insert(s));
    }

    pub fn erase(&mut self, forward: bool) {
        self.write(|e| e.erase(forward));
    }

    pub fn walk(&mut self, m: Move) {
        self.write(|e| e.step(m));
    }

    pub fn mark(&mut self) {
        self.write(|e| e.all = !e.text.is_empty());
    }

    /// Termina de escribir. Devuelve si se estaba escribiendo.
    pub fn finish(&mut self, keep: bool) -> bool {
        let Some(e) = self.editor.entry.take() else { return false };
        match e.field {
            Field::Message => self.mail.text = e.text,
            Field::Who => self.mail.name = e.text,
            _ => return self.finish_sheet(e, keep),
        }
        true
    }

    fn finish_sheet(&mut self, e: Entry, keep: bool) -> bool {
        let d = &mut self.editor.draft;
        if !keep {
            d.revert();
            return true;
        }
        if e.field == Field::Name {
            let name = d.free_name(&e.text, Some(d.tab));
            if let Some(s) = d.sheets.get_mut(d.tab) {
                s.name = name;
            }
        }
        self.save();
        true
    }

    /// La columna de la derecha. Devuelve dónde acaba.
    pub fn options(&mut self, ui: &mut Ui, at: (f32, f32), w: f32) -> f32 {
        let mut f = Form { ui, x: at.0, y: at.1, w };
        let Some(d) = self.editor.draft.design() else { return at.1 };
        match self.editor.draft.piece() {
            Some(p) => self.piece_options(&mut f, d, p),
            None => self.panel_options(&mut f, d),
        }
        f.y - GAP
    }

    fn piece_options(&self, f: &mut Form, d: &Design, p: &Piece) {
        let i = self.editor.draft.chosen.unwrap_or_default();
        f.ui.text(f.x, f.y + 23.0, title(p), 18.0, 600, INK);
        const UP: &[&[(f32, f32)]] = &[&[(5.0, 12.0), (10.0, 7.0), (15.0, 12.0)]];
        const DOWN: &[&[(f32, f32)]] = &[&[(5.0, 8.0), (10.0, 13.0), (15.0, 8.0)]];
        const TWO: &[&[(f32, f32)]] = &[
            &[(7.0, 7.0), (16.0, 7.0), (16.0, 16.0), (7.0, 16.0), (7.0, 7.0)],
            &[(4.0, 13.0), (4.0, 4.0), (13.0, 4.0)],
        ];
        const BIN: &[&[(f32, f32)]] = &[
            &[(4.0, 6.0), (16.0, 6.0)],
            &[(8.0, 6.0), (8.0, 4.0), (12.0, 4.0), (12.0, 6.0)],
            &[(6.0, 6.0), (7.0, 16.0), (13.0, 16.0), (14.0, 6.0)],
        ];
        let x = f.x + f.w - 4.0 * 36.0 - 12.0;
        let last = i + 1 == d.pieces.len();
        for (k, (lines, able, act)) in
            [(UP, i > 0, Do::Up), (DOWN, !last, Do::Down), (TWO, true, Do::Duplicate), (BIN, true, Do::Remove)]
                .into_iter()
                .enumerate()
        {
            f.ui.icon(x + k as f32 * 40.0, f.y, lines, able, Act::Do(act));
        }
        f.y += 36.0 + GAP;
        if p.kind.measures() {
            f.title("Dato");
            let open = self.editor.open == Some(Pick::Main);
            f.expander(&long(&p.metric), open, Act::Open(Pick::Main));
            if open {
                self.choose(f, |m| match p.kind {
                    Kind::Wide => total(m).is_some(),
                    Kind::Row => true,
                    // Sin saber cuánto es «lleno», un arco no significa nada.
                    Kind::Gauge => fills(m) || metric(m).is_some_and(|m| m.low),
                    _ => !m.ends_with("@*"),
                });
            }
        }
        self.unread(f, p);
        if p.kind.measures() && (p.kind != Kind::Chart || p.head) {
            let hint = metric(&p.metric).map_or("", |m| m.short);
            f.field(self.editor.entry.as_ref(), Field::Label, "Nombre", &p.label, hint);
        }
        if p.kind.room() > 0 && !p.metric.ends_with("@*") {
            f.title(match p.kind {
                Kind::Stats | Kind::Table => "Datos",
                Kind::Pulse | Kind::Gauge => "Debajo",
                Kind::Rings => "Aros",
                Kind::Levels => "Columnas",
                Kind::Tiles | Kind::Banner => "Fichas",
                _ => "Al lado",
            });
            let open = self.editor.open == Some(Pick::More);
            let mut items: Vec<_> = vec![];
            for m in &p.more {
                // Solo se puede quitar así lo que se conoce por su nombre.
                if let Some(m) = metric(m) {
                    items.push((format!("{}  ×", apart(m)), false, Act::Metric(m.id)));
                }
            }
            if p.more.len() < p.kind.room() || open {
                items.push((if open { "Listo".into() } else { "+ Añadir".to_owned() }, open, Act::Open(Pick::More)));
            }
            f.chips(items);
            if open {
                self.choose(f, |m| !m.ends_with("@*") && m != p.metric && (!p.kind.shares() || fills(m)));
            }
        }
        match p.kind {
            Kind::Title => {
                f.field(self.editor.entry.as_ref(), Field::Title, "Texto", &p.text, "Sin texto");
                f.switch("Icono de Framelay", p.logo, Act::Set(Set::Logo));
            }
            Kind::Row if total(&p.metric).is_some() || metric(&p.metric).is_some_and(|m| m.top > 0.0) => {
                f.switch("Barra", p.bar, Act::Set(Set::Bar));
            }
            Kind::Chart => {
                let one = |n, v| (n, p.plot == v, Act::Set(Set::Plot(v)));
                f.segments(
                    "Tipo",
                    vec![one("Rellena", Plot::Area), one("Línea", Plot::Line), one("Barras", Plot::Bars)],
                );
                f.slider(self, Slider::Height, "Alto");
                if p.metric == "Performance.Frametime" {
                    let one = |n, v| (n, p.guide == v, Act::Set(Set::Guide(v)));
                    let items =
                        vec![one("No", 0.0), one("30", 30.0), one("60", 60.0), one("120", 120.0), one("144", 144.0)];
                    f.segments("Línea de referencia, en FPS", items);
                }
                f.switch("Nombre y valor encima", p.head, Act::Set(Set::Head));
            }
            Kind::Tip => {
                f.switch("Solo si algo va al límite", p.only, Act::Set(Set::Only));
                f.note("Sale del uso de la gráfica, del hilo más cargado del procesador y de la VRAM.", SOFT);
            }
            Kind::Sep => {
                f.switch("Línea visible", p.line, Act::Set(Set::Line));
                f.slider(self, Slider::Height, "Hueco");
            }
            Kind::Pulse => f.slider(self, Slider::Height, "Alto de la línea"),
            Kind::Levels => f.slider(self, Slider::Height, "Alto"),
            Kind::Rings => f.switch("Lista al lado", p.head, Act::Set(Set::Head)),
            Kind::Gauge if metric(&p.metric).is_some_and(|m| m.low) => {
                let one = |n, v| (n, p.guide == v, Act::Set(Set::Guide(v)));
                let ends = [("60", 60.0), ("120", 120.0), ("144", 144.0), ("165", 165.0), ("240", 240.0)];
                f.segments("Hasta cuántos FPS llega", ends.map(|(n, v)| one(n, v)).to_vec());
                if p.metric == "Performance.FPS" {
                    f.switch("Marca del 1 % low", p.line, Act::Set(Set::Line));
                }
            }
            _ => {}
        }
        if p.kind.mates() && p.more.iter().any(|m| mate(m).is_some()) {
            f.switch("Temperatura junto al uso", p.mate, Act::Set(Set::Mate));
        }
        if p.kind.plates() {
            f.switch("Ritmo de fotogramas", p.trail, Act::Set(Set::Trail));
            f.slider(self, Slider::Plate, "Opacidad de las fichas");
        }
        if p.kind.tints() {
            f.switch("Un color por componente", p.tint, Act::Set(Set::Tint));
        }
        if p.kind != Kind::Sep {
            let name = match p.kind {
                Kind::Stats | Kind::Table => "Color de los valores",
                Kind::Rings if p.tint => "Color de la cifra",
                Kind::Tiles | Kind::Banner => "Color de la ficha grande",
                _ => "Color",
            };
            f.colors(name, &COLORS, p.color, Set::Color);
        }
        if p.kind.measures() && p.kind != Kind::Chart && alerts(&p.metric, None).is_some() {
            f.switch("Avisar en amarillo", p.alert.is_some(), Act::Set(Set::Alert));
            let low = metric(&p.metric).is_some_and(|m| m.low);
            f.slider(self, Slider::Alert, if low { "Si baja de" } else { "A partir de" });
        }
        if p.kind != Kind::Sep {
            f.slider(self, Slider::PieceSize, "Tamaño");
        }
        if d.strip {
            f.switch("Debajo de la tira", p.below, Act::Set(Set::Below));
        } else {
            let one = |n, v| (n, p.half == v, Act::Set(Set::Half(v)));
            f.segments("Ancho", vec![one("Toda la línea", false), one("Media línea", true)]);
        }
        f.chips(vec![("Opciones del panel".into(), false, Act::Empty)]);
    }

    /// Las métricas que este equipo sabe medir, por componente.
    fn choose(&self, f: &mut Form, fits: impl Fn(&str) -> bool) {
        let Some(p) = self.editor.draft.piece() else { return };
        let main = self.editor.open == Some(Pick::Main);
        let on = |m: &str| if main { p.metric == m } else { p.more.iter().any(|x| x == m) };
        let base = |m: &str| m.split('@').next().unwrap_or_default().to_owned();
        let able = |m: &str| self.possible.as_ref().is_none_or(|p| p.contains(&base(m)));
        for (group, list) in METRICS {
            let list = list.iter().filter(|m| fits(m.id) && (able(m.id) || on(m.id)));
            let items: Vec<_> = list.map(|m| (m.name.to_owned(), on(m.id), Act::Metric(m.id))).collect();
            if !items.is_empty() {
                f.y -= 8.0;
                f.ui.text(f.x, f.y + 11.0, group, 14.0, 400, SOFT);
                f.y += 21.0;
                f.chips(items);
            }
        }
    }

    /// Avisa de lo que ahora saldría con una raya. Lo del juego no: aún puede no haber ninguno.
    fn unread(&self, f: &mut Form, p: &Piece) {
        let own = p.kind.measures().then_some(&p.metric);
        let mut lost: Vec<String> = vec![];
        for m in own.into_iter().chain(&p.more).filter(|m| !m.starts_with("Performance.")) {
            let mut rows = self.rows.iter().filter(|r| r.request == *m).peekable();
            if rows.peek().is_some() && rows.all(|r| r.number().is_none()) {
                lost.push(long(m).to_lowercase());
            }
        }
        if !lost.is_empty() {
            f.note(&format!("Ahora no se puede leer: {}. Saldrá «—».", lost.join(", ")), Color(0xffc24b, 1.0));
        }
    }

    fn panel_options(&self, f: &mut Form, d: &Design) {
        let scope = &self.editor.scope;
        let draft = &self.editor.draft;
        let Some(sheet) = draft.sheets.get(draft.tab) else { return };
        f.ui.text(f.x, f.y + 18.0, "Panel", 18.0, 600, INK);
        f.y += 24.0 + GAP - 4.0;
        let names: Vec<&str> = self.config.names().collect();
        if names.len() > 1 {
            f.title("Para qué juego");
            let label = |n: &str| if n == GLOBAL { "Todos".into() } else { n.to_owned() };
            f.chips(names.iter().map(|n| (label(n), n == scope, Act::Scope((*n).into()))).collect());
            if !self.own_look().is_empty() {
                f.y -= GAP - 7.0;
                f.chips(vec![("Usar lo mismo que en todos".into(), false, Act::Inherit)]);
            }
        }
        f.field(self.editor.entry.as_ref(), Field::Name, "Nombre del diseño", &sheet.name, "Sin nombre");
        let one = |n, v| (n, d.strip == v, Act::Set(Set::Strip(v)));
        f.segments("Forma", vec![one("Columna", false), one("Tira", true)]);
        f.title("Sitio");
        let cell = (f.w - 12.0) / 3.0;
        for k in 0..9 {
            let (x, y) = ((k % 3) as f32 / 2.0, (k / 3) as f32 / 2.0);
            let r = Rect::new(f.x + (k % 3) as f32 * (cell + 6.0), f.y + (k / 3) as f32 * 36.0, cell, 30.0);
            let t = f.ui.tap(r, 9.0, Act::Set(Set::Place(x, y)));
            let on = (d.at.0 - x).abs() < 0.004 && (d.at.1 - y).abs() < 0.004;
            f.ui.c.fill(r, 9.0, if on { INK } else { FILL.fade(if t.hover { 2.0 } else { 1.0 }) });
        }
        f.y += 102.0 + GAP;
        f.note("O arrastra «Mover» y déjalo donde quieras.", SOFT);
        f.slider(self, Slider::Size, "Tamaño");
        if !d.strip {
            f.slider(self, Slider::Width, "Ancho");
        }
        f.colors("Fondo", &BACKS, d.background, Set::Back);
        f.slider(self, Slider::Opacity, "Opacidad del fondo");
        f.slider(self, Slider::Gap, "Espacio entre piezas");
        f.slider(self, Slider::Padding, "Margen interior");
        f.slider(self, Slider::Radius, "Esquinas");
        f.switch("Borde", d.border, Act::Set(Set::Border));
        f.switch("Sombra en las letras", d.shadow, Act::Set(Set::Shadow));
        f.switch("Fondo difuminado, sin caja", d.fade, Act::Set(Set::Fade));
        f.switch("Pegado al borde", d.stuck, Act::Set(Set::Stuck));
        if d.stuck && !d.edges().contains(&true) {
            f.note("Se nota al ponerlo en un borde de la pantalla.", SOFT);
        }
        let mut items = vec![("Duplicar diseño", Do::CopySheet)];
        if original(&sheet.name).is_some() {
            items.push(("Volver al original", Do::Factory));
        }
        if draft.sheets.len() > 1 {
            items.push(("Borrar diseño", Do::RemoveSheet));
        }
        items.extend([("Copiar código", Do::Share), ("Pegar código", Do::Paste)]);
        f.chips(items.into_iter().map(|(n, d)| (n.to_owned(), false, Act::Do(d))).collect());
        f.note("El código sirve para pasarle este diseño a otra persona.", SOFT);
    }
}

/// Con qué nombre se guarda el diseño incluido que se llama así.
fn original(name: &str) -> Option<&'static str> {
    PRESETS.iter().find(|p| p.1 == name).map(|p| p.0)
}

/// Nombre de una métrica junto a las de otros componentes: «Uso GPU», «Uso CPU».
fn apart(m: &Metric) -> String {
    let same = METRICS.iter().flat_map(|g| g.1).filter(|x| x.name == m.name).count();
    if same > 1 { format!("{} {}", m.name, m.short) } else { m.name.into() }
}

/// Nombre de una métrica fuera de su grupo: «Gráfica: temperatura».
fn long(id: &str) -> String {
    let mut all = METRICS.iter().flat_map(|g| g.1.iter().map(|m| (g.0, m)));
    match all.find(|m| m.1.id == id) {
        Some(("Gráfica" | "Procesador" | "Discos", m)) => {
            let group = METRICS.iter().find(|g| g.1.iter().any(|x| x.id == id)).map_or("", |g| g.0);
            format!("{group}: {}", m.name.to_lowercase().replace("vram", "VRAM"))
        }
        Some((_, m)) => m.name.into(),
        // Escrita a mano en el archivo.
        None => id.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_metrics_read_the_same() {
        let mut names: Vec<_> = METRICS.iter().flat_map(|g| g.1).map(apart).collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!((names.len(), apart(metric("CPU.Usage.Total").unwrap())), (n, "Uso CPU".into()));
    }

    #[test]
    fn writing_in_a_field() {
        let mut e = Entry::new(Field::Name, "Tira".into());
        e.insert("Año");
        assert_eq!((e.text.as_str(), e.at), ("Año", 3), "lo marcado se sustituye");
        e.step(Move::Left);
        e.erase(false);
        assert_eq!((e.text.as_str(), e.at), ("Ao", 1));
        e.insert("ñ\n");
        e.step(Move::Home);
        e.erase(false);
        e.erase(true);
        assert_eq!((e.text.as_str(), e.at), ("ño", 0));
        e.step(Move::End);
        e.erase(true);
        e.insert(&"x".repeat(99));
        assert_eq!((e.text.chars().count(), e.at), (NAME, NAME));
        e.all = true;
        e.erase(false);
        e.erase(false);
        assert_eq!((e.text.as_str(), e.at), ("", 0));
    }

    #[test]
    fn alerts_only_where_they_mean_something() {
        assert_eq!(alerts("GPU.Memory.Used", Some(12.0)), Some((1.0, 12.0, 0.5, 11.0, "GB")));
        assert_eq!(alerts("Performance.FPS.Low1", None).map(|a| a.4), Some("FPS"));
        assert_eq!(alerts("GPU.Temperature.HotSpot", None), Some((10.0, 110.0, 1.0, 90.0, "°C")));
        assert_eq!(
            (alerts("GPU.Power", None).map(|a| a.4), alerts("CPU.Power.Package", None).map(|a| a.4)),
            (Some("W"), Some("W"))
        );
        assert!(alerts("GPU.Clock.Core", None).is_none() && alerts("Storage.Read", None).is_none());
        for (_, m) in METRICS.iter().flat_map(|g| g.1.iter().map(|m| (g.0, m))) {
            assert!(alerts(m.id, None).is_none_or(|a| a.0 < a.1 && a.3 >= a.0 && a.3 <= a.1), "{}", m.id);
        }
    }

    #[test]
    fn metrics_are_told_apart_by_their_component() {
        assert_eq!(long("GPU.Temperature.Core"), "Gráfica: temperatura");
        assert_eq!((long("Performance.FPS"), long("X.Y")), ("FPS".into(), "X.Y".into()));
    }
}
