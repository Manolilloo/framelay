//! Las piezas que son un diseño entero: pulso, aros, arco, niveles, fichas, rótulo y tabla.
//! Lo que se reserva para cada cifra es lo que ocuparía la más ancha normal: nada baila.

use super::*;
use crate::design::{FRAMES, mate, tone};
use std::f32::consts::{PI, TAU};

const FPS: &str = "Performance.FPS";
/// Pista vacía de un aro, una columna o un arco.
const TRACK: Paint = Paint(0xffffff, 0.14);
/// Inclinación del rótulo: lo que se desplaza por cada punto de alto.
const SLANT: f32 = 0.2126;

/// Tinta que mejor se lee sobre un color.
fn over(c: u32) -> u32 {
    let l = light(c) + 0.05;
    if 1.05 / l > l / 0.054 { WHITE } else { 0x0b0e14 }
}

fn arc(at: Point, r: f32, from: f32, to: f32) -> impl DoubleEndedIterator<Item = Point> {
    // Puntos de sobra para que ni el aro más grande parezca un polígono.
    let n = (((to - from).abs() * r.max(1.0).sqrt() * 1.6).ceil() as usize).max(2);
    (0..=n).map(move |i| {
        let a = from + (to - from) * i as f32 / n as f32;
        (at.0 + a.cos() * r, at.1 + a.sin() * r)
    })
}

/// Una línea de la tabla.
struct Line {
    name: String,
    tone: u32,
    /// Uso, temperatura y consumo, cada uno en su columna.
    cells: [Option<Shown>; 3],
    /// Lo que no va en columnas, con su nombre si hace falta.
    free: Vec<(Option<String>, Shown)>,
}

impl Pen<'_> {
    /// Ancho que se reserva: el de la cifra más larga que se espera con esa unidad.
    fn steady(&mut self, v: &Shown, size: f32) -> Result<f32> {
        let model = match v.unit {
            "GB" | "GHz" | "MB/s" => "00,0",
            "°" => "00",
            _ => "000",
        };
        let ink = Paint(WHITE, 1.0);
        let most = self.value(&Shown { number: model.into(), ..v.clone() }, size, ink)?.1;
        Ok(self.value(v, size, ink)?.1.max(most))
    }

    /// El valor, más pequeño si no cabe en `max`. Devuelve también lo que ocupa.
    fn fitted(&mut self, v: &Shown, size: f32, max: f32, c: Paint) -> Result<(Words, f32)> {
        let w = self.steady(v, size)?;
        self.value(v, if w > max { (size * max / w * 0.99).max(1.0) } else { size }, c)
    }

    fn share_of(&self, m: &str) -> Option<f32> {
        self.share(m, self.number(m)).flatten().map(|v| v.clamp(0.0, 1.0))
    }

    /// Los datos de debajo: «GPU 97 % 72°», con el nombre una sola vez por componente. `side`: de 0 a 1,
    /// hacia qué lado del ancho. Devuelve lo que necesita.
    fn foot(&mut self, lead: Option<String>, more: &[String], e: f32, w: f32, side: f32, y: f32) -> Result<f32> {
        let (small, soft, ink) = (e * 0.93, Paint(SOFT, 1.0), Paint(WHITE, 1.0));
        let (mut all, mut last, mut x) = (vec![], String::new(), 0.0);
        if let Some(l) = lead {
            let r = self.run(&l, small, 500)?;
            x += r.w;
            all.push((0.0, vec![(r, small, ink)], 0.0));
        }
        for m in more {
            let name = self.name(m);
            if name != last {
                x += if all.is_empty() { 0.0 } else { e * 1.1 };
                let r = self.run(&name, small, 450)?;
                let w = r.w;
                all.push((x, vec![(r, small, soft)], w));
                x += w;
                last = name;
            }
            x += e * 0.45;
            let v = self.shown(m);
            let (words, own) = self.value(&v, e, ink)?;
            all.push((x, words, own));
            x += self.steady(&v, e)?;
        }
        let from = (w - x).max(0.0) * side;
        for (at, words, own) in all {
            let own = if words.len() > 1 { own } else { words[0].0.w };
            self.words(words, own, from + at, y);
        }
        Ok(x)
    }

    /// Nombre que hay que poner junto a una cifra que no son los FPS, o el que se haya escrito.
    fn caption(&self, p: &Piece) -> Option<String> {
        (p.metric != FPS || !p.label.is_empty()).then(|| self.label(p))
    }

    pub(super) fn pulse(&mut self, p: &Piece, w: f32, e: f32, main: Paint, keep: &mut f32) -> Result<Block> {
        let (k, f) = (self.k, e * 5.6);
        let (words, own) = self.value(&self.shown(&p.metric), f, main)?;
        *keep = keep.max(own).max(f * 1.05);
        let line = p.height * k;
        let high = line.max(f * 0.8);
        let (mid, long) = (high / 2.0, w - *keep - e * 0.9);
        self.words(words, own, w - *keep, mid);
        if long > e && self.feed.charts {
            self.frames(p.color, (0.0, mid - line / 2.0), (long, line));
        }
        let (caption, mut need, mut h) = (self.caption(p), *keep + e * 4.0, high);
        if caption.is_some() || !p.more.is_empty() {
            let l = e * LINE;
            h += e * 0.3 + l;
            need = need.max(self.foot(caption, &p.more, e, w, 1.0, h - l / 2.0)?);
        }
        Ok(self.done(need, h))
    }

    /// La línea de cada fotograma, que aparece por la izquierda y acaba en un punto.
    fn frames(&mut self, ink: u32, at: Point, (w, h): (f32, f32)) {
        let k = self.k;
        let (dot, edge) = (4.0 * k, 5.0 * k);
        let empty = vec![];
        let all = self.feed.trails.get(FRAMES).unwrap_or(&empty);
        let most = ((w / (2.2 * k)) as usize).clamp(2, POINTS);
        let recent = &all[all.len().saturating_sub(most)..];
        let Some((usual, limit)) =
            frames_scale(&all[all.len().saturating_sub(most * 4)..]).filter(|_| recent.len() > 1)
        else {
            // Sin datos no hay línea: solo se ve su sitio.
            return self.rect(at.0 + w * 0.5, at.1 + h / 2.0, w * 0.5, k.max(1.0), 0.0, Paint(0xffffff, 0.2));
        };
        let step = (w - edge) / (most - 1) as f32;
        let start = at.0 + (w - edge) - step * (recent.len() - 1) as f32;
        // Lo normal va por el centro. Un tirón sube cada vez menos, pero nunca se aplana arriba.
        let level = |v: f32| {
            let d = v / usual - 1.0;
            let up = if d > 0.0 { d * 1.2 / (1.0 + d * 1.2) } else { d };
            at.1 + h - edge - (0.5 + 0.5 * up).clamp(0.0, 1.0) * (h - 2.0 * edge)
        };
        let line: Vec<Point> = recent.iter().enumerate().map(|(i, v)| (start + i as f32 * step, level(*v))).collect();
        let (alert, wide) = (if ink == ORANGE { WHITE } else { ORANGE }, 2.4 * k);
        let jumps: Vec<(usize, f32)> = (1..recent.len() - 1)
            .filter(|i| recent[*i] > limit)
            .map(|i| (i, (i as f32 / recent.len() as f32 * 2.0).min(1.0)))
            .collect();
        let end = line[line.len() - 1];
        let peaks: Vec<_> = jumps.iter().map(|(i, seen)| (line[i - 1..=i + 1].to_vec(), *seen)).collect();
        self.items.push((Shape::Trace(line, wide, 0.5), Paint(ink, 1.0)));
        for (peak, seen) in peaks {
            self.items.push((Shape::Trace(peak, wide, 0.0), Paint(alert, seen)));
        }
        self.rect(end.0 - dot, end.1 - dot, 2.0 * dot, 2.0 * dot, dot, Paint(alert, 1.0));
    }

    pub(super) fn rings(&mut self, p: &Piece, w: f32, e: f32, main: Paint) -> Result<Block> {
        let (d, thick, step) = (e * 11.4, e * 0.64, e * 0.87);
        let c = (d / 2.0, d / 2.0);
        // La lista, al lado: nombre, valor y temperatura, en columnas.
        let mut list = vec![];
        for m in p.more.iter().filter(|_| p.head) {
            let name = self.run(&self.name(m), e, 600)?;
            let v = self.shown(m);
            let (words, own) = self.value(&v, e * 1.3, Paint(WHITE, 1.0))?;
            let room = self.steady(&v, e * 1.3)?;
            let side = match mate(m).filter(|_| p.mate) {
                Some(t) => {
                    let v = self.shown(t);
                    let (words, own) = self.value(&v, e, Paint(SOFT, 1.0))?;
                    Some((words, own, self.steady(&v, e)?))
                }
                None => None,
            };
            list.push((name, if p.tint { tone(m) } else { SOFT }, words, own, room, side));
        }
        let names = list.iter().map(|l| l.0.w).fold(0.0, f32::max);
        let values = list.iter().map(|l| l.4).fold(0.0, f32::max);
        let sides = list.iter().filter_map(|l| l.5.as_ref()).map(|s| s.2).fold(0.0, f32::max);
        let gap = e * 0.85;
        let mut need = d;
        if !list.is_empty() {
            need += e * 1.3 + names + gap + values + if sides > 0.0 { gap + sides } else { 0.0 };
        }
        let x0 = if list.is_empty() { ((w - d) / 2.0).max(0.0) } else { 0.0 };
        let c = (c.0 + x0, c.1);
        for (i, m) in p.more.iter().enumerate() {
            let r = d / 2.0 - thick / 2.0 - i as f32 * step;
            let ring = |to: f32| arc(c, r, -PI / 2.0, -PI / 2.0 + to).collect::<Vec<_>>();
            self.items.push((Shape::Trace(ring(TAU), thick, 0.0), TRACK));
            if let Some(v) = self.share_of(m).filter(|v| *v > 0.0) {
                let ink = if p.tint { tone(m) } else { p.color };
                self.items.push((Shape::Trace(ring(v.max(0.004) * TAU), thick, 0.0), Paint(ink, 1.0)));
            }
        }
        // La cifra cabe en el aro de dentro, tenga los dígitos que tenga.
        let hole = d - 2.0 * thick - 2.0 * step * p.more.len().saturating_sub(1) as f32;
        let (v, small) = (self.shown(&p.metric), e * 0.93);
        let (words, own) = self.fitted(&v, e * 2.8, hole * 0.78, main)?;
        self.words(words, own, c.0 - own / 2.0, c.1 - e * 0.62);
        let label = self.run(&self.label(p), small, 450)?;
        let small = small * (hole * 0.66 / label.w).min(1.0);
        let label = self.run(&self.label(p), small, 450)?;
        self.on(label.clone(), small, c.0 - label.w / 2.0, c.1 + e * 1.4, Paint(SOFT, 1.0));
        let (pitch, n) = (e * 2.15, list.len() as f32);
        let x = d + e * 1.3;
        for (i, (name, ink, words, own, _, side)) in list.into_iter().enumerate() {
            let y = c.1 + (i as f32 - (n - 1.0) / 2.0) * pitch;
            self.on(name, e, x, y, Paint(ink, 1.0));
            let right = x + names + gap + values;
            self.words(words, own, right - own, y);
            if let Some((words, own, _)) = side {
                self.words(words, own, right + gap + sides - own, y);
            }
        }
        Ok(self.done(need, d))
    }

    pub(super) fn gauge(&mut self, p: &Piece, w: f32, e: f32, main: Paint) -> Result<Block> {
        const N: usize = 44;
        let (r, thick) = (e * 8.4, e * 0.93);
        let own = 2.0 * r;
        let c = (own.max(w) / 2.0, r);
        let (from, to) = (PI * 0.86, PI * 2.14);
        let low = metric(&p.metric).is_some_and(|m| m.low);
        let part = |v: Option<f64>| v.map(|v| (v as f32 / p.guide.max(1.0)).clamp(0.0, 1.0));
        let share = if low { part(self.number(&p.metric)) } else { self.share_of(&p.metric) };
        let hot = if p.color == ORANGE { WHITE } else { ORANGE };
        let (mut off, mut on, mut last) = (vec![], vec![], vec![]);
        for i in 0..N {
            let at = |i: f32| from + (to - from) * i / N as f32;
            let (a, b) = (at(i as f32 + 0.12), at(i as f32 + 0.88));
            let mut cell: Vec<Point> = arc(c, r, a, b).collect();
            cell.extend(arc(c, r - thick, a, b).rev());
            match share {
                Some(v) if (i as f32 + 0.5) / N as f32 <= v => {
                    if i > N * 5 / 6 {
                        &mut last
                    } else {
                        &mut on
                    }
                }
                _ => &mut off,
            }
            .push(cell);
        }
        let end = if main.0 == p.color { Paint(hot, 1.0) } else { main };
        for (cells, ink) in [(off, TRACK), (on, main), (last, end)] {
            if !cells.is_empty() {
                self.items.push((Shape::Many(cells), ink));
            }
        }
        if let Some(v) = p.marks().and_then(|m| part(self.number(m))) {
            let a = from + (to - from) * v;
            let at = |r: f32| (c.0 + a.cos() * r, c.1 + a.sin() * r);
            let mark = vec![at(r - thick - e * 0.95), at(r - thick - e * 0.3)];
            self.items.push((Shape::Trace(mark, e * 0.26, 0.0), Paint(0xffffff, 1.0)));
        }
        let hole = (r - thick - e) * 2.0;
        let (words, wide) = self.fitted(&self.shown(&p.metric), e * 5.6, hole * 0.9, main)?;
        self.words(words, wide, c.0 - wide / 2.0, c.1 - e * 0.9);
        let label = self.run(&self.label(p), e, 450)?;
        let small = e * (hole * 0.7 / label.w).min(1.0);
        let label = self.run(&self.label(p), small, 450)?;
        self.on(label.clone(), small, c.0 - label.w / 2.0, c.1 + e * 2.1, Paint(SOFT, 1.0));
        // El arco acaba por debajo del centro.
        let mut h = c.1 + r * (to - TAU).sin() + e * 0.2;
        let mut need = own;
        if !p.more.is_empty() {
            h += e * 0.25 + e * LINE;
            need = need.max(self.foot(None, &p.more, e, own.max(w), 0.5, h - e * LINE / 2.0)?);
        }
        Ok(self.done(need, h))
    }

    pub(super) fn levels(&mut self, p: &Piece, w: f32, e: f32) -> Result<Block> {
        const N: usize = 16;
        let n = p.more.len();
        if n == 0 {
            return self.vacant(e);
        }
        let (small, gap) = (e * 0.86, e * 0.75);
        let mut list = vec![];
        for m in &p.more {
            let name = self.run(&self.name(m), small, 450)?;
            let v = self.shown(m);
            let (words, own) = self.value(&v, e, Paint(WHITE, 1.0))?;
            list.push((name, words, own, self.steady(&v, e)?, self.share_of(m)));
        }
        let most = list.iter().map(|l| l.3.max(l.0.w)).fold(e * 1.6, f32::max);
        let need = most * n as f32 + gap * (n - 1) as f32;
        let col = (w - gap * (n - 1) as f32) / n as f32;
        // Alto entero por casilla: todas iguales.
        let pitch = (p.height * self.k / N as f32).round().max(2.0);
        let (cell, high) = ((pitch * 0.68).round().max(1.0), pitch * N as f32);
        let hot = if p.color == ORANGE { WHITE } else { ORANGE };
        for (i, (name, words, own, _, share)) in list.into_iter().enumerate() {
            let x = i as f32 * (col + gap);
            let lit = share.map_or(0, |v| (v * N as f32).round() as usize);
            for j in 0..N {
                let ink = match j {
                    _ if j >= lit => TRACK,
                    14.. => Paint(hot, 1.0),
                    11.. => Paint(AMBER, 1.0),
                    _ => Paint(p.color, 1.0),
                };
                let y = high - (j + 1) as f32 * pitch + (pitch - cell);
                self.rect(x, y, col, cell, (cell / 2.0).min(2.0 * self.k), ink);
            }
            self.words(words, own, x + (col - own) / 2.0, high + e * 0.95);
            let nw = name.w;
            self.on(name, small, x + (col - nw) / 2.0, high + e * 2.15, Paint(SOFT, 1.0));
        }
        Ok(self.done(need, high + e * 2.7))
    }

    /// Una pieza sin ningún dato elegido. En el juego no ocupa nada.
    fn vacant(&mut self, e: f32) -> Result<Block> {
        if !self.feed.editing {
            return Ok(Block::default());
        }
        let r = self.run("Elige qué datos enseña", e, 450)?;
        let w = self.on(r, e, 0.0, e * LINE / 2.0, Paint(SOFT, 1.0));
        Ok(self.done(w, e * LINE))
    }

    /// Dibuja otra pieza dentro de esta.
    fn nest(&mut self, p: &Piece, w: f32, e: f32, x: f32, y: f32) -> Result<()> {
        let mine = std::mem::take(&mut self.items);
        let inner = self.chart(p, w, e)?;
        self.items = mine;
        self.items.extend(inner.items.into_iter().map(|mut i| {
            i.0.shift(x, y);
            i
        }));
        Ok(())
    }

    pub(super) fn tiles(&mut self, p: &Piece, w: f32, e: f32) -> Result<Block> {
        let (gap, pad, tall, round) = (e * 0.5, e * 0.95, e * 5.4, e * 1.25);
        let trail = p.trail && self.feed.charts;
        let rows = p.more.len().div_ceil(2) + usize::from(trail);
        let h = rows.max(1) as f32 * (tall + gap) - gap;
        let big = if rows == 0 { w } else { w * 0.42 };
        let back = if p.alarmed(self.number(&p.metric)) && p.color != AMBER { AMBER } else { p.color };
        let ink = over(back);
        let plate = Paint(self.back, p.plate / 100.0);
        self.rect(0.0, 0.0, big, h, round, Paint(back, 1.0));
        // Las cifras grandes van juntas y su último trazo asoma un poco.
        let inner = ((big - 2.0 * pad) * 0.96).max(1.0);
        // Con una sola fila, la cifra se queda por debajo de su nombre.
        let most = (e * 4.9).min((h - 2.0 * pad - e * 1.5) / 0.71);
        let label = self.run(&self.label(p), e * 1.05, 600)?;
        let mut need: f32 = if rows == 0 { label.w + 2.0 * pad } else { (label.w + 2.0 * pad) / 0.42 };
        self.on(label, e * 1.05, pad, pad + e * 0.55, Paint(ink, 1.0));
        let (words, own) = self.fitted(&self.shown(&p.metric), most, inner, Paint(ink, 1.0))?;
        let size = words[0].1;
        self.words(words, own, pad, h - pad - size * 0.355);
        let (x0, right) = (big + gap, w - big - gap);
        for (i, m) in p.more.iter().enumerate() {
            // La última, si va sola, ocupa la línea.
            let alone = i + 1 == p.more.len() && i % 2 == 0;
            let tw = if alone { right } else { (right - gap) / 2.0 };
            let (x, y) = (x0 + (i % 2) as f32 * (tw + gap), (i / 2) as f32 * (tall + gap));
            self.rect(x, y, tw, tall, round, plate);
            let (small, room) = (e * 0.93, tw - 2.0 * pad);
            let name = self.run(&self.name(m), small, 450)?;
            let least = (name.w + 2.0 * pad) * if alone { 1.0 } else { 2.0 };
            need = need.max((least + 2.0 * gap) / 0.58);
            self.on(name, small, x + pad, y + pad + e * 0.4, Paint(SOFT, 1.0));
            let base = y + tall - pad - e * 0.62;
            if let Some(t) = mate(m).filter(|_| p.mate) {
                let (words, own) = self.value(&self.shown(t), small, Paint(SOFT, 1.0))?;
                need = need.max((least + (own + e * 0.5) * if alone { 1.0 } else { 2.0 } + 2.0 * gap) / 0.58);
                self.words(words, own, x + pad + room - own, y + pad + e * 0.4);
            }
            let (words, own) = self.fitted(&self.shown(m), e * 1.85, room.max(e), Paint(WHITE, 1.0))?;
            let size = words[0].1;
            self.words(words, own, x + pad, base + (e * 1.85 - size) * 0.355);
        }
        if trail {
            let y = h - tall;
            self.rect(x0, y, right, tall, round, plate);
            let room = right - 2.0 * pad;
            let head = pad + e * 1.35;
            let bars = Piece {
                plot: Plot::Bars,
                head: false,
                height: (tall - head - pad) / self.k,
                ..Piece::new(Kind::Chart)
            };
            let small = e * 0.93;
            let v = self.shown(FRAMES);
            let (words, own) = self.value(&v, small, Paint(WHITE, 1.0))?;
            let name = self.run("Frametime", small, 450)?;
            if name.w + e * 0.5 + own <= room {
                self.on(name, small, x0 + pad, y + pad + e * 0.4, Paint(SOFT, 1.0));
            }
            self.words(words, own, x0 + pad + room - own, y + pad + e * 0.4);
            self.nest(&bars, room, e, x0 + pad, y + head)?;
        }
        Ok(self.done(need, h))
    }

    pub(super) fn banner(&mut self, p: &Piece, w: f32, e: f32, main: Paint) -> Result<Block> {
        let h = e * 5.4;
        let (lean, gap, pad, small) = (h * SLANT, e * 0.29, e * 1.75, e * 0.93);
        let slab = |x: f32, y0: f32, y1: f32, w: f32| {
            let at = |y: f32| x + (h - y) * SLANT;
            vec![(at(y0), y0), (at(y0) + w, y0), (at(y1) + w, y1), (at(y1), y1)]
        };
        let plate = Paint(self.back, p.plate / 100.0);
        // Cada ficha se mide antes de saber dónde empieza todo.
        let v = self.shown(&p.metric);
        let f = e * 3.7;
        let block = if main.0 == p.color { p.color } else { main.0 };
        let ink = Paint(over(block), 1.0);
        let (words, own) = self.value(&v, f, ink)?;
        let most = self.steady(&v, f)?;
        let label = self.run(&self.label(p), e * 1.2, 650)?;
        let first = 2.0 * pad + most + e * 0.55 + label.w;
        let mut list = vec![];
        for m in &p.more {
            let name = self.run(&self.name(m), small, 600)?;
            let v = self.shown(m);
            let (words, own) = self.value(&v, e * 1.9, Paint(WHITE, 1.0))?;
            let most = self.steady(&v, e * 1.9)?;
            let side = match mate(m).filter(|_| p.mate) {
                Some(t) => {
                    let v = self.shown(t);
                    let most = self.steady(&v, e * 1.25)?;
                    Some((self.value(&v, e * 1.25, Paint(0xd5d9e1, 1.0))?, most))
                }
                None => None,
            };
            let wide = most + side.as_ref().map_or(0.0, |s| s.1 + e * 0.7);
            list.push((name.w.max(wide) + 2.0 * pad, name, words, own, most, side, m));
        }
        let trail = p.trail && self.feed.charts;
        let long = e * 12.5;
        let total = first
            + list.iter().map(|l| l.0 + gap).sum::<f32>()
            + if trail { gap + long + 2.0 * pad } else { 0.0 }
            + lean;
        let mut x = ((w - total) / 2.0).max(0.0);
        let mid = h / 2.0;
        self.items.push((Shape::Many(vec![slab(x, 0.0, h, first)]), Paint(block, 1.0)));
        let at = x + lean / 2.0 + pad + (most - own) / 2.0;
        self.words(words, own, at, mid);
        self.on(label, e * 1.2, at + own + e * 0.55, mid + (f - e * 1.2) * 0.355, ink);
        x += first + gap;
        for (wide, name, words, own, most, side, m) in list {
            self.items.push((Shape::Many(vec![slab(x, 0.0, h, wide)]), plate));
            let ink = if p.tint { tone(m) } else { p.color };
            // La barra sigue la inclinación de la ficha.
            let line = h * 0.08;
            if let Some(v) = self.share_of(m).filter(|v| wide * v >= line / 2.0) {
                self.items.push((Shape::Many(vec![slab(x, h - line, h, wide * v)]), Paint(ink, 1.0)));
            }
            let top = x + pad + lean * 0.72;
            let low = x + pad + lean * 0.4;
            self.on(name, small, top, h * 0.27, Paint(if p.tint { ink } else { SOFT }, 1.0));
            self.words(words, own, low, h * 0.62);
            if let Some(((words, own), _)) = side {
                self.words(words, own, low + most + e * 0.7, h * 0.62 + (e * 1.9 - e * 1.25) * 0.355);
            }
            x += wide + gap;
        }
        if trail {
            self.items.push((Shape::Many(vec![slab(x, 0.0, h, long + 2.0 * pad)]), plate));
            let line = Piece { plot: Plot::Line, head: false, height: h * 0.62 / self.k, ..Piece::new(Kind::Chart) };
            self.nest(&line, long, e, x + lean / 2.0 + pad, h * 0.19)?;
        }
        Ok(self.done(total, h))
    }

    /// Reparte los datos por componente, en el orden en que se eligieron.
    fn lines(&self, more: &[String]) -> Vec<Line> {
        let mut all: Vec<Line> = vec![];
        let line = |name: String, m: &str| Line { name, tone: tone(m), cells: [None, None, None], free: vec![] };
        for m in more {
            let (v, short) = (self.shown(m), self.name(m));
            let place = match m.as_str() {
                m if m.contains(".Memory.") => None,
                "GPU.Usage.Total" | "CPU.Usage.Total" => Some(0),
                "GPU.Temperature.Core" | "CPU.Temperature.Package" => Some(1),
                "GPU.Power" | "CPU.Power.Package" => Some(2),
                _ => None,
            };
            if let Some(c) = place {
                let i = all.iter().position(|l| l.name == short).unwrap_or_else(|| {
                    all.push(line(short, m));
                    all.len() - 1
                });
                all[i].cells[c] = Some(v);
            } else if let Some(l) = all.iter_mut().find(|l| l.name == short && l.free.len() == 1) {
                l.free.push((None, v));
            } else if m.starts_with("Performance.FPS.")
                && let Some(l) = all.iter_mut().find(|l| l.name == "FPS" && l.free.len() == 1)
            {
                l.free.push((Some(short), v));
            } else {
                let mut l = line(short, m);
                l.free.push((None, v));
                all.push(l);
            }
        }
        all
    }

    pub(super) fn table(&mut self, p: &Piece, e: f32) -> Result<Block> {
        let all = self.lines(&p.more);
        if all.is_empty() {
            return self.vacant(e);
        }
        let (s, gap) = (e * 1.4, e * 0.95);
        let (small, pitch) = (s * 0.78, s * 1.3);
        let (mut names, mut cols) = (0f32, [0f32; 3]);
        for l in &all {
            names = names.max(self.run(&l.name, s, 650)?.w);
            for (c, v) in cols.iter_mut().zip(&l.cells) {
                if let Some(v) = v {
                    *c = c.max(self.steady(v, s)?);
                }
            }
        }
        let ink = Paint(p.color, 1.0);
        let mut need = names;
        let n = all.len() as f32;
        for (i, l) in all.into_iter().enumerate() {
            let y = (i as f32 + 0.5) * pitch;
            let name = self.run(&l.name, s, 650)?;
            self.on(name, s, 0.0, y, Paint(if p.tint { l.tone } else { SOFT }, 1.0));
            let mut x = names + gap;
            for (c, v) in cols.iter().zip(l.cells) {
                if let Some(v) = v {
                    let (words, own) = self.value(&v, s, ink)?;
                    self.words(words, own, x + c - own, y);
                    need = need.max(x + c);
                }
                x += if *c > 0.0 { c + gap } else { 0.0 };
            }
            let mut x = names + gap;
            for (label, v) in l.free {
                if let Some(label) = label {
                    let r = self.run(&label, small, 500)?;
                    x += self.on(r, small, x, y + (s - small) * 0.355, ink) + e * 0.4;
                }
                let (words, own) = self.value(&v, s, ink)?;
                self.words(words, own, x, y);
                x += self.steady(&v, s)?;
                need = need.max(x);
                x += gap;
            }
        }
        Ok(self.done(need, n * pitch))
    }
}
