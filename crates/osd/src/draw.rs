//! Coloca y dibuja las piezas de un diseño. Vale para cualquier destino de Direct2D.

use crate::{
    advice::Advice,
    board::{Row, Shown, frames_scale},
    design::{AMBER, Design, EM, Kind, ORANGE, Piece, Plot, WHITE, metric, total},
    text::{Fonts, Run},
};
use std::collections::HashMap;
use windows::{
    Win32::Graphics::Direct2D::{Common::*, *},
    core::Result,
};
use windows_numerics::Vector2;

const SOFT: u32 = 0xb4b9c4;
/// Lo que ocupa una línea de texto respecto al tamaño de su letra.
const LINE: f32 = 1.3;
/// Puntos que se dibujan como mucho en una gráfica de línea.
const POINTS: usize = 240;

/// Lo que hay que enseñar.
pub struct Feed<'a> {
    pub rows: &'a [Row],
    /// Valores anteriores de cada métrica con gráfica, del más antiguo al más reciente. De
    /// «Performance.Frametime», uno por fotograma.
    pub trails: &'a HashMap<String, Vec<f32>>,
    pub advice: Advice,
    /// Aviso que se añade al final.
    pub notice: Option<&'a str>,
    /// En el editor también se ve el sitio de lo que ahora no aparece.
    pub editing: bool,
    /// Falso: sin gráficas.
    pub charts: bool,
}

/// Lo que ha llegado a ocupar cada pieza: solo crece, para que nada baile al cambiar una cifra.
/// Hay que vaciarlo al cambiar de diseño o de tamaño.
pub type Keep = HashMap<usize, f32>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Paint(u32, f32);

enum Shape {
    Text(Run, (f32, f32)),
    Box(Area, f32),
    /// Línea del grosor indicado o, sin él, una figura rellena.
    Path(Vec<(f32, f32)>, Option<f32>),
}

impl Shape {
    fn shift(&mut self, x: f32, y: f32) {
        match self {
            Self::Text(_, at) => *at = (at.0 + x, at.1 + y),
            Self::Box(a, _) => (a.x, a.y) = (a.x + x, a.y + y),
            Self::Path(p, _) => p.iter_mut().for_each(|p| *p = (p.0 + x, p.1 + y)),
        }
    }
}

type Item = (Shape, Paint);

/// Todo medido y en su sitio.
pub struct Layout {
    /// Lo dibujado de cada pieza. Lo que no es de ninguna lleva un número que no existe.
    items: Vec<(usize, Item)>,
    /// Sitio de cada pieza. Falta en las que ahora no se ven.
    pub areas: Vec<Option<Area>>,
    pub size: (i32, i32),
    /// Escala con la que ha cabido.
    pub scale: f32,
    back: Paint,
    radius: f32,
    border: bool,
    shadow: bool,
}

/// Una pieza ya medida, con su esquina en el origen.
#[derive(Default)]
struct Block {
    items: Vec<Item>,
    w: f32,
    h: f32,
}

struct Pen<'a> {
    fonts: &'a mut Fonts,
    feed: &'a Feed<'a>,
    items: Vec<Item>,
    /// Escala general.
    k: f32,
    strip: bool,
}

/// Texto medido y su color, a la espera de sitio.
type Words = Vec<(Run, f32, Paint)>;

impl Pen<'_> {
    fn run(&mut self, s: &str, size: f32, weight: u16) -> Result<Run> {
        self.fonts.run(s, size, weight)
    }

    /// Coloca el texto con las mayúsculas centradas en `y`.
    fn on(&mut self, r: Run, size: f32, x: f32, y: f32, c: Paint) -> f32 {
        let (w, top) = (r.w, y + size * 0.355 - r.base);
        self.items.push((Shape::Text(r, (x, top)), c));
        w
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, c: Paint) {
        if w > 0.0 && h > 0.0 {
            self.items.push((Shape::Box(Area { x, y, w, h }, radius), c));
        }
    }

    fn row(&self, m: &str) -> Option<&Row> {
        self.feed.rows.iter().find(|r| r.request == m).or_else(|| self.feed.rows.iter().find(|r| r.metric() == m))
    }

    fn number(&self, m: &str) -> Option<f64> {
        self.row(m).and_then(Row::number)
    }

    fn shown(&self, m: &str) -> Shown {
        self.row(m).map(Row::shown).unwrap_or_default()
    }

    /// Número con su unidad más pequeña. Devuelve también lo que ocupa.
    fn value(&mut self, v: &Shown, size: f32, c: Paint) -> Result<(Words, f32)> {
        let c = if v.dim { Paint(SOFT, 1.0) } else { c };
        let n = self.run(&v.number, size, 600)?;
        let mut w = n.w;
        let mut all = vec![(n, size, c)];
        if !v.unit.is_empty() {
            // En una cifra enorme la unidad solo acompaña.
            let small = size * if size > 26.0 * self.k { 0.42 } else { 0.8 };
            let gap = if v.unit == "°" { 0.0 } else { size.min(20.0 * self.k) * 0.16 };
            let u = self.run(v.unit, small, 500)?;
            w += gap + u.w;
            all.push((u, small, c));
        }
        Ok((all, w))
    }

    /// Palabras seguidas a partir de `x`. `w` es lo que se midió, para repartir el hueco.
    fn words(&mut self, all: Words, w: f32, x: f32, y: f32) {
        let own: f32 = all.iter().map(|r| r.0.w).sum();
        let gap = if all.len() > 1 { (w - own) / (all.len() - 1) as f32 } else { 0.0 };
        let mut x = x;
        // Una unidad pequeña comparte línea base con su número, no el centro.
        let base = all.first().map_or(0.0, |r| r.1);
        for (r, size, c) in all {
            x += self.on(r, size, x, y + (base - size) * 0.355, c) + gap;
        }
    }

    fn label(&self, p: &Piece) -> String {
        if !p.label.is_empty() {
            return p.label.clone();
        }
        let own = || self.row(&p.metric).map_or(p.metric.clone(), |r| r.label.clone());
        metric(&p.metric).map_or_else(own, |m| m.short.into())
    }

    fn name(&self, m: &str) -> String {
        let own = || self.row(m).map_or(m.to_owned(), |r| r.label.clone());
        metric(m).map_or_else(own, |m| m.short.into())
    }

    fn done(&mut self, w: f32, h: f32) -> Block {
        Block { items: std::mem::take(&mut self.items), w, h }
    }

    /// `room`: ancho disponible. `e`: tamaño de letra. `keep`: lo máximo que ha ocupado la cifra grande.
    fn piece(&mut self, p: &Piece, room: f32, e: f32, keep: &mut f32) -> Result<Block> {
        let color = Paint(p.color, 1.0);
        let main = if p.alarmed(self.number(&p.metric)) { Paint(AMBER, 1.0) } else { color };
        let (ink, soft, small, l) = (Paint(WHITE, 1.0), Paint(SOFT, 1.0), e * 0.93, e * LINE);
        match p.kind {
            Kind::Title => {
                let mut x = 0.0;
                if p.logo {
                    self.logo(e * 1.4);
                    x = e * 1.9;
                }
                let r = self.run(&p.text, e, 650)?;
                x += self.on(r, e, x, e * 0.7, color);
                Ok(self.done(x, e * 1.4))
            }
            Kind::Big => {
                let f = e * if self.strip { 1.9 } else { 3.7 };
                let (words, w) = self.value(&self.shown(&p.metric), f, main)?;
                let name = self.run(&self.label(p), e, 500)?;
                let mut side = vec![(name, None)];
                for m in &p.more {
                    let label = self.run(&self.name(m), small, 450)?;
                    let v = self.value(&self.shown(m), e, ink)?;
                    side.push((label, Some(v)));
                }
                // Un hueco mínimo de dos cifras y pico: de 9 a 10 no se mueve nada.
                *keep = keep.max(w).max(f * 1.05);
                let (step, n) = (e * 1.35, side.len() as f32);
                let h = if self.strip { f * 0.86 } else { (f * 0.86).max(n * step) };
                self.words(words, w, 0.0, h / 2.0);
                let from = *keep + e * 0.8;
                let (mut wide, mut x) = (0f32, from);
                for (i, (name, v)) in side.into_iter().enumerate() {
                    let y = if self.strip { h / 2.0 } else { h / 2.0 + (i as f32 - (n - 1.0) / 2.0) * step };
                    let first = v.is_none();
                    let mut end =
                        x + self.on(name, if first { e } else { small }, x, y, if first { ink } else { soft });
                    if let Some((v, w)) = v {
                        self.words(v, w, end + e * 0.5, y);
                        end += e * 0.5 + w;
                    }
                    wide = wide.max(end);
                    x = if self.strip { end + e } else { from };
                }
                Ok(self.done(wide, h))
            }
            Kind::Stats => {
                let mut all = vec![];
                for m in &p.more {
                    let label = self.run(&self.name(m), small, 450)?;
                    let v = self.value(&self.shown(m), e, color)?;
                    all.push((label.w.max(v.1), label, v));
                }
                let own = all.iter().map(|a| a.0).sum::<f32>();
                let gaps = all.len().saturating_sub(1) as f32;
                let need = own + gaps * e * 0.9;
                let gap = if self.strip || gaps == 0.0 { e * 0.9 } else { ((room - own) / gaps).max(e * 0.9) };
                let mut x = 0.0;
                for (w, label, (v, vw)) in all {
                    self.on(label, small, x, e * 0.62, soft);
                    self.words(v, vw, x, e * 1.87);
                    x += w + gap;
                }
                Ok(self.done(need, e * 2.5))
            }
            Kind::Row => {
                let list: Vec<(String, Shown, Option<f64>)> = if p.metric.ends_with("@*") {
                    // Una línea por dispositivo, con su nombre.
                    let rows = self.feed.rows.iter().filter(|r| r.request == p.metric);
                    let name = |r: &Row| r.label.split_once(" · ").map(|n| n.1.to_owned());
                    rows.map(|r| (name(r).unwrap_or_else(|| self.label(p)), r.shown(), r.number())).collect()
                } else {
                    vec![(self.label(p), self.shown(&p.metric), self.number(&p.metric))]
                };
                let list = if list.is_empty() { vec![(self.label(p), Shown::default(), None)] } else { list };
                let single = list.len() == 1;
                let (mut need, mut y) = (0f32, 0.0);
                for (label, v, n) in list {
                    let name = self.run(&label, small, 450)?;
                    let main = if p.alarmed(n) { Paint(AMBER, 1.0) } else { color };
                    let mut values = vec![self.value(&v, e, main)?];
                    if single {
                        for m in &p.more {
                            values.push(self.value(&self.shown(m), e, ink)?);
                        }
                    }
                    let gap = e * 0.7;
                    let right = values.iter().map(|v| v.1).sum::<f32>() + gap * (values.len() - 1) as f32;
                    let mid = y + l / 2.0;
                    let share = self.share(&p.metric, n).filter(|_| p.bar);
                    let nw = self.on(name, small, 0.0, mid, soft);
                    let mut x = if self.strip {
                        let bar = if share.is_some() { e * 3.4 + gap } else { 0.0 };
                        need = need.max(nw + gap + bar + right);
                        nw + gap + bar
                    } else {
                        room - right
                    };
                    if let Some(share) = share {
                        let high = e * 0.42;
                        if self.strip {
                            self.bar(nw + gap, mid, e * 3.4, high, share, main);
                        } else if p.half {
                            need = need.max(nw + gap + right);
                            self.bar(0.0, y + l + e * 0.36, room, high, share, main);
                            y += e * 0.6;
                        } else {
                            // Las barras empiezan y acaban en el mismo sitio en todas las líneas.
                            let from = nw.max(e * 4.7) + gap;
                            let long = (room * 0.23).min(room - right - gap - from);
                            need = need.max(from + e * 1.5 + gap + right);
                            self.bar(from, mid, long, high, share, main);
                        }
                    } else {
                        need = need.max(nw + gap + right);
                    }
                    for (v, w) in values {
                        self.words(v, w, x, mid);
                        x += w + gap;
                    }
                    y += l + if single { 0.0 } else { e * 0.35 };
                }
                Ok(self.done(need, y - if single { 0.0 } else { e * 0.35 }))
            }
            Kind::Wide => {
                let room = if self.strip { 150.0 * self.k } else { room };
                let whole = total(&p.metric).unwrap_or_default();
                let name = self.run(&self.label(p), small, 450)?;
                let (v, w) = self.value(&self.shown(&p.metric), e, main)?;
                let of = self.shown(&whole);
                // Sin saber el total no se dice de cuánto es.
                let of = if of.dim { String::new() } else { format!("de {} {}", of.number, of.unit) };
                let of = self.run(&of, small, 450)?;
                let (gap, mid) = (if of.w > 0.0 { e * 0.35 } else { 0.0 }, l / 2.0);
                let need = name.w + e * 0.7 + w + gap + of.w;
                self.on(name, small, 0.0, mid, soft);
                self.words(v, w, room - w - gap - of.w, mid);
                self.on(of.clone(), small, room - of.w, mid, soft);
                let share = match (self.number(&p.metric), self.number(&whole)) {
                    (Some(a), Some(b)) if b > 0.0 => Some((a / b) as f32),
                    _ => None,
                };
                let high = e * 0.55;
                self.bar(0.0, l + e * 0.36 + high / 2.0, room, high, share, main);
                Ok(self.done(if self.strip { room.max(need) } else { need }, l + e * 0.36 + high))
            }
            Kind::Chart => self.chart(p, if self.strip { 130.0 * self.k } else { room }, e),
            Kind::Tip => {
                let a = self.feed.advice;
                let hidden = p.only && !a.limits();
                if hidden && !self.feed.editing {
                    return Ok(Block::default());
                }
                let (first, then) = if hidden { ("Consejo", "Saldrá si algo va al límite") } else { a.text() };
                let fade = if hidden { 0.5 } else { 1.0 };
                let (a, b) = (self.run(first, e, 600)?, self.run(then, small, 450)?);
                let w = self.on(a, e, 0.0, l / 2.0, Paint(p.color, fade)).max(self.on(
                    b,
                    small,
                    0.0,
                    l * 1.5,
                    Paint(SOFT, fade),
                ));
                Ok(self.done(w, l * 2.0))
            }
            Kind::Sep => {
                let (hair, c) = (self.k.round().max(1.0), Paint(0xffffff, 0.2));
                if self.strip {
                    let w = if p.line { hair } else { p.height * self.k };
                    if p.line {
                        self.rect(0.0, 0.0, hair, EM * self.k * 1.4, 0.0, c);
                    }
                    return Ok(self.done(w, EM * self.k * 1.4));
                }
                let h = p.height * self.k;
                if p.line {
                    self.rect(0.0, ((h - hair) / 2.0).round(), room, hair, 0.0, c);
                }
                Ok(self.done(0.0, h))
            }
        }
    }

    /// Parte de la barra que se llena: solo en lo que tiene un máximo de verdad. El primer nivel dice
    /// si lleva barra; el segundo, si hay lectura.
    fn share(&self, m: &str, v: Option<f64>) -> Option<Option<f32>> {
        if let Some(t) = total(m) {
            let t = self.number(&t).filter(|t| *t > 0.0);
            return Some(v.zip(t).map(|(v, t)| (v / t) as f32));
        }
        let top = metric(m).map(|m| m.top).filter(|t| *t > 0.0)?;
        Some(v.map(|v| v as f32 / top))
    }

    fn bar(&mut self, x: f32, mid: f32, w: f32, h: f32, share: Option<f32>, c: Paint) {
        self.rect(x, mid - h / 2.0, w, h, h / 2.0, Paint(0xffffff, 0.2));
        if let Some(v) = share.filter(|v| *v > 0.0) {
            self.rect(x, mid - h / 2.0, (w * v.min(1.0)).max(h.min(w)), h, h / 2.0, c);
        }
    }

    /// El icono del programa, sin sombras ni brillos.
    fn logo(&mut self, s: f32) {
        let u = s / 1024.0;
        let to = |l: &[(f32, f32)]| l.iter().map(|p| (p.0 * u, p.1 * u)).collect::<Vec<_>>();
        self.rect(0.0, 0.0, s, s, s * 0.22, Paint(0x15181f, 1.0));
        let line = to(&[(60.0, 560.0), (250.0, 560.0), (430.0, 250.0), (575.0, 800.0), (640.0, 640.0)]);
        self.items.push((Shape::Path(line, Some(118.0 * u)), Paint(WHITE, 1.0)));
        let bolt =
            to(&[(900.0, 90.0), (800.0, 420.0), (1010.0, 420.0), (640.0, 960.0), (740.0, 593.0), (560.0, 593.0)]);
        self.items.push((Shape::Path(bolt, None), Paint(0xff6a24, 1.0)));
    }

    fn chart(&mut self, p: &Piece, w: f32, e: f32) -> Result<Block> {
        let (k, small) = (self.k, e * 0.93);
        let frames = p.metric == "Performance.Frametime";
        let guide = if frames && p.guide > 0.0 { 1000.0 / p.guide } else { 0.0 };
        let (mut y, mut need) = (0.0, 0.0);
        if p.head && !self.strip {
            let mid = e * LINE / 2.0;
            let name = self.run(&self.label(p), small, 450)?;
            let (v, vw) = self.value(&self.shown(&p.metric), e, Paint(WHITE, 1.0))?;
            let mut x = self.on(name, small, 0.0, mid, Paint(SOFT, 1.0));
            if guide > 0.0 {
                for i in 0..3 {
                    self.rect(x + e * (0.6 + i as f32 * 0.45), mid, e * 0.28, k.max(1.0), 0.0, Paint(0xffffff, 0.7));
                }
                let r = self.run(&format!("{:.0} FPS", p.guide), small, 450)?;
                x += e * 2.2;
                x += self.on(r, small, x, mid, Paint(SOFT, 1.0));
            }
            need = x + e * 0.7 + vw;
            self.words(v, vw, w - vw, mid);
            y = e * (LINE + 0.4);
        }
        let h = p.height * k;
        let empty = vec![];
        let all = self.feed.trails.get(&p.metric).unwrap_or(&empty);
        let bars = p.plot == Plot::Bars;
        // Barra y hueco enteros: así todas se ven iguales.
        let (one, gap) = ((k * 3.0).round().max(1.0), (k * 3.0).round().max(1.0));
        let most = if bars { ((w + gap) / (one + gap)) as usize } else { POINTS.min(w as usize) }.max(2);
        let recent = &all[all.len().saturating_sub(most)..];
        let usual = frames_scale(&all[all.len().saturating_sub(most * 4)..]);
        let high = recent.iter().copied().fold(0.0, f32::max);
        let natural = metric(&p.metric).map_or(0.0, |m| m.top);
        let top = match (frames, usual) {
            // Un tirón enorme se recorta: si no, aplastaría todo lo demás.
            (true, Some((m, _))) => (m * 2.2).max(guide * 1.15).max(high.min(m * 4.0)),
            (true, None) => 1.0,
            _ if natural > 0.0 => natural,
            _ => (high * 1.15).max(1e-6),
        };
        let level = |v: f32| (v / top).clamp(0.0, 1.0) * (h - k * 2.0) + k;
        if recent.len() < 2 {
            // Sin datos: solo la base.
            self.rect(0.0, y + h - k.max(1.0), w, k.max(1.0), 0.0, Paint(0xffffff, 0.2));
        } else if bars {
            let alert = if p.color == ORANGE { WHITE } else { ORANGE };
            let limit = usual.filter(|_| frames).map_or(f32::INFINITY, |u| u.1);
            for (i, v) in recent.iter().rev().enumerate() {
                let x = (w - one - i as f32 * (one + gap)).round();
                let c = if *v > limit { alert } else { p.color };
                self.rect(x, y + h - level(*v), one, level(*v), (one / 2.0).min(k * 1.5), Paint(c, 1.0));
            }
        } else {
            let step = w / (recent.len() - 1) as f32;
            let line: Vec<_> = recent.iter().enumerate().map(|(i, v)| (i as f32 * step, y + h - level(*v))).collect();
            if p.plot == Plot::Area {
                let mut under = line.clone();
                under.extend([(w, y + h), (0.0, y + h)]);
                self.items.push((Shape::Path(under, None), Paint(p.color, 0.24)));
            }
            self.items.push((Shape::Path(line, Some(1.7 * k)), Paint(p.color, 1.0)));
        }
        if guide > 0.0 && usual.is_some() {
            let (at, dash) = (y + h - level(guide), 3.0 * k);
            let mut x = 0.0;
            while x < w {
                self.rect(x, at, dash.min(w - x), k.max(1.0), 0.0, Paint(0xffffff, 0.5));
                x += dash + 4.0 * k;
            }
        }
        Ok(self.done(if self.strip { w } else { need }, y + h))
    }

    /// Una pieza que quepa: si algo es más largo que su sitio, encoge la letra.
    fn fit(&mut self, p: &Piece, room: f32, keep: &mut f32) -> Result<Block> {
        let e = EM * self.k * p.size / 100.0;
        let b = self.piece(p, room, e, keep)?;
        if self.strip || b.w <= room + 0.5 {
            return Ok(b);
        }
        let (mut b, mut less) = (b, 1.0);
        for _ in 0..6 {
            // La cifra grande guarda su hueco; al encoger se mide de nuevo.
            *keep = 0.0;
            less *= room / b.w * 0.98;
            b = self.piece(p, room, e * less, keep)?;
            if b.w <= room + 0.5 {
                break;
            }
        }
        Ok(b)
    }
}

/// `k`: píxeles por medida del diseño, sin contar el tamaño que diga él. Si no cabe en `max`, encoge.
pub fn layout(fonts: &mut Fonts, d: &Design, feed: &Feed, k: f32, max: (i32, i32), keep: &mut Keep) -> Result<Layout> {
    let mut k = (k * d.size / 100.0).clamp(0.05, 40.0);
    let mut l = once(fonts, d, feed, k, keep)?;
    for _ in 0..3 {
        let fit = (max.0 as f32 / l.size.0 as f32).min(max.1 as f32 / l.size.1 as f32);
        if fit >= 1.0 {
            break;
        }
        keep.clear();
        k = (k * fit * 0.995).max(0.02);
        l = once(fonts, d, feed, k, keep)?;
    }
    l.size = (l.size.0.min(max.0.max(1)), l.size.1.min(max.1.max(1)));
    Ok(l)
}

fn once(fonts: &mut Fonts, d: &Design, feed: &Feed, k: f32, keep: &mut Keep) -> Result<Layout> {
    let mut pen = Pen { fonts, feed, items: vec![], k, strip: d.strip };
    let (pad, gap, inner) = (d.padding * k, d.gap * k, ((d.width - 2.0 * d.padding) * k).max(8.0));
    let mut areas = vec![None; d.pieces.len()];
    let mut items: Vec<(usize, Item)> = vec![];
    let mut place = |i: usize, b: Block, x: f32, y: f32| {
        items.extend(b.items.into_iter().map(|mut it| {
            it.0.shift(x, y);
            (i, it)
        }));
    };
    let skip = |p: &Piece| p.kind == Kind::Chart && !feed.charts;
    let (mut width, mut y) = (d.width * k, pad);
    if d.strip {
        let mut all = vec![];
        for (i, p) in d.pieces.iter().enumerate().filter(|p| !skip(p.1)) {
            // Aquí se guarda el ancho de la pieza entera, que ya incluye el de la cifra.
            let (mut own, room) = (keep.get(&(i + 1000)).copied().unwrap_or_default(), 600.0 * k);
            let b = pen.fit(p, room, &mut own)?;
            keep.insert(i + 1000, own);
            let w = keep.get(&i).copied().unwrap_or_default().max(b.w);
            keep.insert(i, w);
            if b.h > 0.0 {
                all.push((i, b, w));
            }
        }
        let high = all.iter().map(|a| a.1.h).fold(EM * k * LINE, f32::max);
        let mut x = pad;
        for (n, (i, b, w)) in all.into_iter().enumerate() {
            x += if n > 0 { gap * 1.8 } else { 0.0 };
            let top = pad + (high - b.h) / 2.0;
            areas[i] = Some(Area { x, y: top, w: w.max(k), h: b.h });
            place(i, b, x, top);
            x += w;
        }
        width = (x + pad).max(pad * 2.0 + EM * k * 2.0);
        y = pad + high;
    } else {
        let between = 16.0 * k;
        let half = (inner - between) / 2.0;
        let mut blocks = vec![];
        for (i, p) in d.pieces.iter().enumerate().filter(|p| !skip(p.1)) {
            let mut own = keep.get(&i).copied().unwrap_or_default();
            let b = pen.fit(p, if p.half { half } else { inner }, &mut own)?;
            keep.insert(i, own);
            if b.h > 0.0 {
                blocks.push((i, p.half, b));
            }
        }
        let mut blocks = blocks.into_iter().peekable();
        let mut first = true;
        while let Some((i, is_half, b)) = blocks.next() {
            y += if std::mem::take(&mut first) { 0.0 } else { gap };
            let pair = if is_half { blocks.next_if(|n| n.1) } else { None };
            let high = pair.as_ref().map_or(b.h, |p| p.2.h.max(b.h));
            for (i, b, x, w) in std::iter::once((i, b, pad, if is_half { half } else { inner }))
                .chain(pair.map(|(i, _, b)| (i, b, pad + half + between, half)))
            {
                let top = y + (high - b.h) / 2.0;
                areas[i] = Some(Area { x, y: top, w, h: b.h });
                place(i, b, x, top);
            }
            y += high;
        }
    }
    let none = usize::MAX;
    if d.pieces.is_empty() && feed.editing {
        let r = pen.fonts.wrapped("Arrastra aquí la primera pieza", EM * k, 450, inner)?;
        y += EM * k;
        let h = r.h;
        items.push((none, (Shape::Text(r, (pad, y)), Paint(SOFT, 1.0))));
        y += h + EM * k;
    }
    if let Some(n) = feed.notice {
        y += gap.max(EM * k * 0.6);
        let room = if d.strip { (width - 2.0 * pad).max(EM * k * 22.0) } else { inner };
        let r = pen.fonts.wrapped(n, EM * k, 500, room)?;
        width = width.max(r.w.min(room) + 2.0 * pad);
        let h = r.h;
        items.push((none, (Shape::Text(r, (pad, y)), Paint(WHITE, 1.0))));
        y += h;
    }
    let size = (width.ceil().max(1.0) as i32, (y + pad).ceil().max(1.0) as i32);
    let radius = (d.radius * k).min(size.0 as f32 / 2.0).min(size.1 as f32 / 2.0);
    let back = Paint(d.background, d.opacity / 100.0);
    Ok(Layout { items, areas, size, scale: k, back, radius, border: d.border, shadow: d.shadow })
}

fn rect(a: &Area, at: (f32, f32)) -> D2D_RECT_F {
    D2D_RECT_F { left: a.x + at.0, top: a.y + at.1, right: a.x + a.w + at.0, bottom: a.y + a.h + at.1 }
}

/// Cuánto se aparta cada pieza de su sitio, y con qué opacidad.
pub type Lift<'a> = &'a dyn Fn(usize) -> (f32, f32, f32);

/// Dibuja una sola pieza con su esquina en `at`: la que se lleva con el ratón.
pub fn paint_piece(rt: &ID2D1RenderTarget, l: &Layout, i: usize, at: (f32, f32)) -> Result<()> {
    let Some(a) = l.areas.get(i).copied().flatten() else { return Ok(()) };
    // SAFETY: pincel del mismo destino.
    let brush = unsafe { rt.CreateSolidColorBrush(&color(Paint(0, 1.0), 1.0), None)? };
    let own = |n: usize| (0.0, 0.0, if n == i { 1.0 } else { 0.0 });
    paint_items(rt, l, (at.0 - a.x, at.1 - a.y), Some(&own), &brush)
}

fn color(c: Paint, a: f32) -> D2D1_COLOR_F {
    let part = |n: u32| (c.0 >> n & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: c.1 * a }
}

/// Un rectángulo redondeado.
fn round(rect: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }
}

/// Dibuja a partir de `at`, entre `BeginDraw` y `EndDraw`. No borra lo que haya debajo.
/// `lift`: para moverlas en el editor.
pub fn paint(rt: &ID2D1RenderTarget, l: &Layout, at: (f32, f32), lift: Option<Lift>) -> Result<()> {
    // SAFETY: recursos del mismo destino, usados antes de soltarse.
    unsafe {
        let brush = rt.CreateSolidColorBrush(&color(l.back, 1.0), None)?;
        let whole = Area { x: 0.0, y: 0.0, w: l.size.0 as f32, h: l.size.1 as f32 };
        // Sobre transparencia, ClearType deja halos de color.
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        if l.back.1 > 0.0 {
            rt.FillRoundedRectangle(&round(rect(&whole, at), l.radius), &brush);
        }
        if l.border {
            brush.SetColor(&color(Paint(0xffffff, 0.18), 1.0));
            let w = l.scale.max(1.0);
            let inside = Area { x: w / 2.0, y: w / 2.0, w: whole.w - w, h: whole.h - w };
            rt.DrawRoundedRectangle(&round(rect(&inside, at), l.radius - w / 2.0), &brush, w, None);
        }
        paint_items(rt, l, at, lift, &brush)
    }
}

fn paint_items(
    rt: &ID2D1RenderTarget,
    l: &Layout,
    at: (f32, f32),
    lift: Option<Lift>,
    brush: &ID2D1SolidColorBrush,
) -> Result<()> {
    // SAFETY: recursos del mismo destino, usados antes de soltarse.
    unsafe {
        let mut factory = None;
        for (i, (shape, c)) in &l.items {
            let (dx, dy, alpha) = lift.map_or((0.0, 0.0, 1.0), |f| f(*i));
            if alpha <= 0.0 {
                continue;
            }
            let at = (at.0 + dx, at.1 + dy);
            match shape {
                Shape::Text(t, p) => {
                    let v = |x: f32, y: f32| Vector2 { X: at.0 + p.0 + x, Y: at.1 + p.1 + y };
                    if l.shadow {
                        let s = l.scale.max(1.0);
                        brush.SetColor(&color(Paint(0, 0.4), alpha));
                        for (x, y) in [(-s, 0.0), (s, 0.0), (0.0, -s), (0.0, s), (0.0, 2.0 * s)] {
                            rt.DrawTextLayout(v(x, y), &t.layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                        }
                    }
                    brush.SetColor(&color(*c, alpha));
                    rt.DrawTextLayout(v(0.0, 0.0), &t.layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                Shape::Box(a, radius) => {
                    brush.SetColor(&color(*c, alpha));
                    if *radius > 0.0 {
                        rt.FillRoundedRectangle(&round(rect(a, at), *radius), brush);
                    } else {
                        rt.FillRectangle(&rect(a, at), brush);
                    }
                }
                Shape::Path(p, stroke) => {
                    let v = |p: &(f32, f32)| Vector2 { X: at.0 + p.0, Y: at.1 + p.1 };
                    let f = match &factory {
                        Some(f) => f,
                        None => factory.insert(rt.GetFactory()?),
                    };
                    let g = f.CreatePathGeometry()?;
                    let s = g.Open()?;
                    let hollow = stroke.is_some();
                    s.BeginFigure(v(&p[0]), if hollow { D2D1_FIGURE_BEGIN_HOLLOW } else { D2D1_FIGURE_BEGIN_FILLED });
                    let points: Vec<_> = p[1..].iter().map(v).collect();
                    s.AddLines(&points);
                    s.EndFigure(if hollow { D2D1_FIGURE_END_OPEN } else { D2D1_FIGURE_END_CLOSED });
                    s.Close()?;
                    brush.SetColor(&color(*c, alpha));
                    match stroke {
                        Some(w) => rt.DrawGeometry(&g, brush, *w, None),
                        None => rt.FillGeometry(&g, brush, None),
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::{METRICS, PRESETS};
    use serde::Deserialize;
    use serde_json::json;

    fn rows(d: &Design, value: Option<f64>) -> Vec<Row> {
        let one = |m: String| {
            let status = if value.is_some() { "valid" } else { "sensor_unavailable" };
            let unit = if m.contains("Memory") { "byte" } else { "megahertz" };
            let s = json!({ "metric": m, "category": "gpu", "device": "x", "unit": unit, "status": status, "value": value });
            Row::deserialize(json!({ "label": m, "request": m, "sensor": s })).unwrap()
        };
        d.needs().into_iter().map(one).collect()
    }

    fn all_pieces() -> Design {
        let mut d = Design { width: 200.0, ..Design::default() };
        for kind in [Kind::Big, Kind::Chart, Kind::Stats, Kind::Row, Kind::Wide, Kind::Tip, Kind::Title, Kind::Sep] {
            for (half, size) in [(false, 100.0), (true, 220.0), (true, 60.0)] {
                let label = if half { "Un nombre que no cabe de ninguna manera".into() } else { String::new() };
                d.pieces.push(Piece { half, size, label, ..Piece::new(kind) });
            }
        }
        d
    }

    /// Nada se sale de su recuadro, sea cual sea el diseño, el tamaño o lo que marquen los sensores.
    #[test]
    fn everything_fits_inside() {
        let mut fonts = Fonts::new().unwrap();
        let trails = HashMap::from([("Performance.Frametime".to_owned(), vec![12.0, 900.0, 11.0, 13.0])]);
        let mut list: Vec<Design> = PRESETS.iter().map(|p| Design::preset(p.0).unwrap()).collect();
        list.push(all_pieces());
        list.push(Design { strip: true, ..all_pieces() });
        for d in list {
            for value in [None, Some(7.0), Some(123_456_789.0)] {
                for (k, max) in [(0.5, (9000, 9000)), (1.0, (9000, 9000)), (3.0, (9000, 9000)), (1.0, (300, 200))] {
                    let rows = rows(&d, value);
                    let feed = Feed {
                        rows: &rows,
                        trails: &trails,
                        advice: Advice::Gpu,
                        notice: Some("Un aviso bastante largo que ocupa más de una línea"),
                        editing: true,
                        charts: true,
                    };
                    let l = layout(&mut fonts, &d, &feed, k, max, &mut Keep::new()).unwrap();
                    assert!(l.size.0 <= max.0 && l.size.1 <= max.1 && l.size.0 > 3 && l.size.1 > 3, "{:?}", l.size);
                    let fits = |x: f32, y: f32, r: f32, b: f32| {
                        x >= -1.5 && y >= -1.5 && r <= l.size.0 as f32 + 1.5 && b <= l.size.1 as f32 + 1.5
                    };
                    for (i, (s, _)) in &l.items {
                        let ok = match s {
                            // La altura de línea incluye aire por arriba y por abajo.
                            Shape::Text(t, p) => fits(p.0, p.1 + t.h * 0.2, p.0 + t.w, p.1 + t.base),
                            Shape::Box(a, _) => fits(a.x, a.y, a.x + a.w, a.y + a.h),
                            Shape::Path(p, _) => p.iter().all(|p| fits(p.0, p.1, p.0, p.1)),
                        };
                        assert!(ok, "pieza {i} de {:?} a {k} con {value:?}, tira {}", l.size, d.strip);
                    }
                    assert!(l.areas.iter().flatten().all(|a| fits(a.x, a.y, a.x + a.w, a.y + a.h)));
                }
            }
        }
    }

    #[test]
    fn a_strip_only_grows() {
        let (mut fonts, mut keep) = (Fonts::new().unwrap(), Keep::new());
        let (d, trails) = (Design::preset("strip").unwrap(), HashMap::new());
        let mut width = |v: f64| {
            let rows = rows(&d, Some(v));
            let feed =
                Feed { rows: &rows, trails: &trails, advice: Advice::Fine, notice: None, editing: false, charts: true };
            layout(&mut fonts, &d, &feed, 1.0, (9000, 9000), &mut keep).unwrap().size.0
        };
        let (a, b, c) = (width(7.0), width(777.0), width(7.0));
        assert!(b > a && c == b, "{a} {b} {c}");
    }

    #[test]
    fn a_missing_reading_draws_no_bar_nor_line() {
        let mut fonts = Fonts::new().unwrap();
        let bright = |d: &Design, v, fonts: &mut Fonts| {
            let rows = rows(d, v);
            let f = Feed {
                rows: &rows,
                trails: &HashMap::new(),
                advice: Advice::Waiting,
                notice: None,
                editing: false,
                charts: true,
            };
            let l = layout(fonts, d, &f, 1.0, (9000, 9000), &mut Keep::new()).unwrap();
            // Las pistas son blancas y casi transparentes; lo que indica un valor es opaco.
            l.items.iter().filter(|i| !matches!(i.1.0, Shape::Text(..)) && i.1.1.1 > 0.3).count()
        };
        let mut d = Design::default();
        for m in METRICS.iter().flat_map(|g| g.1) {
            d.pieces.push(Piece { bar: true, ..Piece::plain(m.id) });
            d.pieces.push(Piece { metric: m.id.into(), ..Piece::new(Kind::Chart) });
        }
        d.pieces.push(Piece::new(Kind::Wide));
        assert_eq!(bright(&d, None, &mut fonts), 0);
        assert!(bright(&d, Some(50.0), &mut fonts) > 0);
    }

    #[test]
    fn hidden_pieces_leave_no_gap() {
        let mut fonts = Fonts::new().unwrap();
        let mut high = |advice, editing, charts| {
            let tip = Piece { only: true, ..Piece::new(Kind::Tip) };
            let d = Design { pieces: vec![Piece::new(Kind::Big), tip, Piece::new(Kind::Chart)], ..Design::default() };
            let f = Feed { rows: &[], trails: &HashMap::new(), advice, notice: None, editing, charts };
            layout(&mut fonts, &d, &f, 1.0, (9000, 9000), &mut Keep::new()).unwrap().size.1
        };
        let full = high(Advice::Gpu, false, true);
        assert!(high(Advice::Fine, false, true) < full && high(Advice::Fine, true, true) == full);
        assert!(high(Advice::Gpu, false, false) < full);
    }
}
