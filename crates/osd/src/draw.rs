//! Coloca y dibuja el contenido. Vale para cualquier destino de Direct2D.

use crate::{
    board::{Board, Design, Part, frames_scale},
    text::{Fonts, Run},
};
use windows::{
    Win32::Graphics::Direct2D::{Common::*, *},
    core::Result,
};
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub design: Design,
    /// Tamaño de la letra, en píxeles reales. Todo lo demás es proporcional.
    pub font: f32,
    /// Del fondo. El texto siempre es opaco.
    pub opacity: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Ink {
    Bright,
    Soft,
    Track,
    Frame,
    Accent,
}

enum Item {
    Text(Run, (f32, f32), Ink),
    Box(D2D_RECT_F, f32, Ink),
}

/// Todo medido y en su sitio.
pub struct Layout {
    items: Vec<Item>,
    pub size: (i32, i32),
    opacity: f32,
    radius: f32,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn ink(dim: bool) -> Ink {
    if dim { Ink::Soft } else { Ink::Bright }
}

struct Pen<'a> {
    fonts: &'a mut Fonts,
    items: Vec<Item>,
}

impl Pen<'_> {
    /// Coloca el texto con su línea base en `y` y devuelve cuánto ocupa.
    fn on(&mut self, r: &Run, x: f32, y: f32, i: Ink) -> f32 {
        self.items.push(Item::Text(r.clone(), (x, y - r.base), i));
        r.w
    }

    /// Valores seguidos, separados por un punto.
    fn parts(&mut self, parts: &[Part], size: f32, gap: f32) -> Result<(Vec<(Run, Ink)>, f32)> {
        let mut all = vec![];
        for p in parts {
            all.push((self.fonts.run(&p.text, size, 600)?, ink(p.dim)));
        }
        let w = all.iter().map(|r| r.0.w).sum::<f32>() + gap * all.len().saturating_sub(1) as f32;
        Ok((all, w))
    }
}

/// `width`: la mínima. Con el mismo contenido se le pasa la anterior para que el panel no baile.
pub fn layout(fonts: &mut Fonts, b: &Board, look: Look, width: i32, max: (i32, i32)) -> Result<Layout> {
    let u = look.font;
    let mut p = Pen { fonts, items: vec![] };
    let (size, radius) = match look.design {
        Design::Line => line(&mut p, b, u, width as f32, max.0 as f32)?,
        _ => panel(&mut p, b, u, width as f32, max.0 as f32, look.design == Design::Fps)?,
    };
    let size = ((size.0.ceil() as i32).clamp(1, max.0.max(1)), (size.1.ceil() as i32).clamp(1, max.1.max(1)));
    Ok(Layout { items: p.items, size, opacity: look.opacity.clamp(0.0, 1.0), radius })
}

fn panel(p: &mut Pen, b: &Board, u: f32, width: f32, max: f32, only: bool) -> Result<((f32, f32), f32)> {
    let (px, py) = (u * 1.25, u * 1.1);
    // Primero se mide todo; la anchura la decide la línea más larga.
    let big = match &b.fps {
        Some(f) => Some((p.fonts.run(&f.text, u * 3.7, 600)?, ink(f.dim))),
        None => None,
    };
    let unit = p.fonts.run("FPS", u, 600)?;
    let mut notes = vec![];
    for (label, v) in &b.notes {
        notes.push((p.fonts.run(label, u * 0.94, 450)?, p.fonts.run(&v.text, u, 600)?, ink(v.dim)));
    }
    let mut rows = vec![];
    for l in &b.lines {
        let (parts, w) = p.parts(&l.parts, u, u * 0.7)?;
        rows.push((p.fonts.run(&l.label, u, 450)?, l.bar, parts, w));
    }
    let side = notes.iter().map(|n| n.0.w + n.1.w + u * 0.45).fold(unit.w, f32::max);
    let head = big.as_ref().map_or(0.0, |f| f.0.w.max(u * 3.6) + u * 0.75 + if only { unit.w } else { side });
    let (bars, gap) = (b.lines.iter().any(|l| l.bar.is_some()), u * 0.85);
    // Las etiquetas largas no llevan barra: no deben estrechar las de las demás.
    let left = rows.iter().filter(|r| r.1.is_some()).map(|r| r.0.w).fold(0.0, f32::max);
    let with = |r: &(Run, Option<f32>, Vec<(Run, Ink)>, f32)| {
        if r.1.is_some() { left + u * 5.6 + r.3 + gap * 2.0 } else { r.0.w + r.3 + gap }
    };
    let body = rows.iter().map(with).fold(head, f32::max);
    let body = if b.frames.is_some() && !only { body.max(u * 14.0) } else { body };
    let body = if b.notice.is_some() { body.max(u * 17.0) } else { body };
    let w = (body + 2.0 * px).max(width).min(max.max(1.0));
    let (one, gap_f) = frame_bar(u);
    // Un número entero de barras: así la gráfica llega justo a los dos bordes.
    let snug = 2.0 * px + ((w - 2.0 * px + gap_f) / (one + gap_f)).ceil() * (one + gap_f) - gap_f;
    let w = if b.frames.is_some() && !only && snug <= max { snug.ceil() } else { w };
    let inner = (w - 2.0 * px).max(1.0);
    let mut y = py;
    if let Some((run, i)) = &big {
        // Las cifras no tienen rabo: se ajusta a su altura visible.
        let tall = u * 3.7 * 0.71;
        let base = y + tall;
        let x = px + p.on(run, px - u * 0.12, base, *i).max(u * 3.6) + u * 0.6;
        // «FPS» arriba y lo demás debajo, alineado con la base de la cifra.
        let step = u * 1.22;
        let n = if only { 0 } else { notes.len() };
        let first = base - step * n as f32;
        p.on(&unit, x, first, Ink::Bright);
        for (k, (label, v, i)) in notes.iter().take(n).enumerate() {
            let at = first + step * (k + 1) as f32;
            let lw = p.on(label, x, at, Ink::Soft);
            p.on(v, x + lw + u * 0.45, at, *i);
        }
        // Con muchas notas, «FPS» sube por encima de la cifra: se baja todo.
        let up = (y + u * 0.72 - first).max(0.0);
        if up > 0.0 {
            for i in &mut p.items {
                if let Item::Text(_, at, _) = i {
                    at.1 += up;
                }
            }
        }
        y = base + up;
    }
    if let (Some(f), false) = (&b.frames, only) {
        y += if y > py { u * 0.95 } else { 0.0 };
        y += frames(p, f, (px, y), (inner, u * 2.0), u);
    }
    if !rows.is_empty() {
        y += if y > py { u * 1.05 } else { 0.0 };
        let right = px + inner;
        let widest = rows.iter().filter(|r| r.1.is_some()).map(|r| r.3).fold(0.0, f32::max);
        let last = rows.len() - 1;
        for (n, (label, bar, parts, pw)) in rows.iter().enumerate() {
            let base = y + u * 0.73;
            p.on(label, px, base, if bars { Ink::Bright } else { Ink::Soft });
            if let Some(v) = bar {
                let (x, h) = (px + left + gap, u * 0.46);
                let long = (right - widest - gap - x).max(u);
                p.items.push(Item::Box(rect(x, base - u * 0.36 - h / 2.0, long, h), h / 2.0, Ink::Track));
                let fill = (long * v).max(h);
                p.items.push(Item::Box(rect(x, base - u * 0.36 - h / 2.0, fill, h), h / 2.0, Ink::Bright));
            }
            let mut x = right - pw;
            for (r, i) in parts {
                x += p.on(r, x, base, *i) + u * 0.7;
            }
            y = base + if n == last { 0.0 } else { u * 0.82 };
        }
    }
    if let Some(n) = &b.notice {
        y += if y > py { u * 0.9 } else { 0.0 };
        let r = p.fonts.wrapped(n, u, 500, inner)?;
        p.items.push(Item::Text(r.clone(), (px, y), Ink::Bright));
        y += r.h - u * 0.3;
    }
    Ok(((w, y + py), u * 1.15))
}

/// Ancho de una barra y hueco, enteros: así todas se ven iguales.
fn frame_bar(u: f32) -> (f32, f32) {
    ((u * 0.22).round().max(1.0), (u * 0.19).round().max(1.0))
}

/// Una barra por fotograma, la más reciente a la derecha. Devuelve lo que ocupa de alto.
fn frames(p: &mut Pen, f: &[f32], at: (f32, f32), size: (f32, f32), u: f32) -> f32 {
    let (w, gap) = frame_bar(u);
    let n = ((size.0 + gap) / (w + gap)) as usize;
    let end = at.0 + size.0;
    let scale = frames_scale(&f[f.len().saturating_sub(n * 4)..]);
    for k in 0..n {
        let x = (end - w - k as f32 * (w + gap)).round();
        let v = f.len().checked_sub(k + 1).map(|i| f[i]);
        let (h, i) = match (v, scale) {
            (Some(v), Some((m, limit))) => {
                ((v / (m * 2.1)).clamp(0.08, 1.0) * size.1, if v > limit { Ink::Accent } else { Ink::Frame })
            }
            // Sin fotogramas todavía: solo la base, para que se vea que no hay datos.
            _ => (w, Ink::Track),
        };
        p.items.push(Item::Box(rect(x, at.1 + size.1 - h, w, h), (w / 2.0).min(u * 0.12), i));
    }
    size.1
}

fn line(p: &mut Pen, b: &Board, u: f32, width: f32, max: f32) -> Result<((f32, f32), f32)> {
    let (px, sep, high) = (u * 1.15, u * 1.15, u * 2.7);
    let mut cells: Vec<(Vec<(Run, Ink)>, f32)> = vec![];
    let mut cell = |runs: Vec<(Run, Ink)>| {
        let w = runs.iter().map(|r| r.0.w).sum::<f32>() + u * 0.5 * (runs.len() - 1) as f32;
        cells.push((runs, w));
    };
    if let Some(f) = &b.fps {
        cell(vec![(p.fonts.run(&f.text, u * 1.9, 600)?, ink(f.dim)), (p.fonts.run("FPS", u * 0.94, 450)?, Ink::Soft)]);
    }
    for (label, v) in &b.notes {
        cell(vec![(p.fonts.run(label, u * 0.94, 450)?, Ink::Soft), (p.fonts.run(&v.text, u, 600)?, ink(v.dim))]);
    }
    for l in &b.lines {
        let mut runs = vec![(p.fonts.run(&l.label, u * 0.94, 450)?, Ink::Soft)];
        runs.extend(p.parts(&l.parts, u, 0.0)?.0);
        cell(runs);
    }
    let (mut x, mut y, mut wide) = (px, 0.0, 0f32);
    for (runs, w) in cells {
        // Lo que no cabe a lo ancho pasa a otra fila.
        if x > px && x + sep * 2.0 + w + px > max {
            (x, y) = (px, y + high * 0.8);
        }
        let base = y + high / 2.0 + u * 0.36;
        if x > px {
            p.items.push(Item::Box(rect((x + sep).round(), base - u * 0.9, 1.0, u * 1.1), 0.0, Ink::Track));
            x += sep * 2.0;
        }
        for (n, (r, i)) in runs.iter().enumerate() {
            let lift = if r.h > u * 2.0 { u * 0.32 } else { 0.0 };
            x += if n > 0 { u * 0.5 } else { 0.0 };
            x += p.on(r, x, base + lift, *i);
        }
        wide = wide.max(x);
    }
    let w = (wide + px).max(width);
    y += high;
    if let Some(n) = &b.notice {
        let r = p.fonts.wrapped(n, u, 500, (w - 2.0 * px).max(u * 17.0))?;
        p.items.push(Item::Text(r.clone(), (px, y - u * 0.3), Ink::Bright));
        return Ok(((w.max(r.w + 2.0 * px), y + r.h + u * 0.5), u * 0.95));
    }
    Ok(((w, y), u * 0.95))
}

/// Dibuja a partir de `at`, entre `BeginDraw` y `EndDraw`. No borra lo que haya debajo.
pub fn paint(rt: &ID2D1RenderTarget, l: &Layout, at: (f32, f32)) -> Result<()> {
    let color = |r: f32, g: f32, b: f32, a: f32| D2D1_COLOR_F { r, g, b, a };
    let shift = |r: &D2D_RECT_F| rect(r.left + at.0, r.top + at.1, r.right - r.left, r.bottom - r.top);
    // SAFETY: pinceles del mismo destino, usados antes de soltarse.
    unsafe {
        let brush = |c| rt.CreateSolidColorBrush(&c, None);
        let brushes = [
            (Ink::Bright, brush(color(1.0, 1.0, 1.0, 1.0))?),
            (Ink::Soft, brush(color(0.72, 0.74, 0.78, 1.0))?),
            (Ink::Track, brush(color(1.0, 1.0, 1.0, 0.2))?),
            (Ink::Frame, brush(color(0.62, 0.65, 0.71, 1.0))?),
            (Ink::Accent, brush(color(1.0, 0.416, 0.271, 1.0))?),
        ];
        let pick = |i: Ink| &brushes.iter().find(|b| b.0 == i).unwrap_or(&brushes[0]).1;
        let back = brush(color(0.031, 0.035, 0.043, l.opacity))?;
        // Con poco fondo, el texto lleva sombra para leerse sobre nieve o cielo.
        let shade = (l.opacity < 0.6).then(|| brush(color(0.0, 0.0, 0.0, 0.75 - l.opacity))).transpose()?;
        let r = rect(at.0, at.1, l.size.0 as f32, l.size.1 as f32);
        // Sobre transparencia, ClearType deja halos de color.
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: l.radius, radiusY: l.radius }, &back);
        for i in &l.items {
            match i {
                Item::Text(t, p, ink) => {
                    let v = |d: f32| Vector2 { X: at.0 + p.0 + d, Y: at.1 + p.1 + d };
                    if let Some(s) = &shade {
                        rt.DrawTextLayout(v(1.0), &t.layout, s, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                    rt.DrawTextLayout(v(0.0), &t.layout, pick(*ink), D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                Item::Box(b, 0.0, ink) => rt.FillRectangle(&shift(b), pick(*ink)),
                Item::Box(b, radius, ink) => {
                    let r = D2D1_ROUNDED_RECT { rect: shift(b), radiusX: *radius, radiusY: *radius };
                    rt.FillRoundedRectangle(&r, pick(*ink));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Line;

    fn part(t: &str) -> Part {
        Part { text: t.into(), dim: false }
    }

    fn board(fps: &str) -> Board {
        let line = |l: &str, bar, v: &str| Line { label: l.into(), bar, parts: vec![part(v), part("40°")] };
        Board {
            fps: Some(part(fps)),
            notes: vec![("1 % low".into(), part("41")), ("frametime".into(), part("13,5 ms"))],
            lines: vec![line("GPU", Some(0.2), "21 %"), line("Una línea con un nombre muy largo", None, "3")],
            frames: Some(vec![12.0; 200]),
            notice: None,
        }
    }

    /// Nada se sale de su recuadro, sea cual sea el tamaño o el diseño.
    #[test]
    fn everything_fits_inside() {
        let mut fonts = Fonts::new().unwrap();
        for design in [Design::Panel, Design::Line, Design::Fps] {
            for font in [8.0, 16.0, 40.0] {
                for (b, max) in [(board("74"), 4000), (board("1240"), 4000), (board("74"), 500)] {
                    let l = layout(&mut fonts, &b, Look { design, font, opacity: 0.8 }, 0, (max, 4000)).unwrap();
                    assert!(l.size.0 <= max && l.size.0 > 10 && l.size.1 > 10);
                    if max == 500 {
                        continue;
                    }
                    for i in &l.items {
                        let (x, y, r, b) = match i {
                            // La altura de línea incluye aire por arriba y por abajo.
                            Item::Text(t, p, _) => (p.0, p.1 + t.h * 0.2, p.0 + t.w, p.1 + t.base),
                            Item::Box(b, ..) => (b.left, b.top, b.right, b.bottom),
                        };
                        let inside = x >= 0.0 && y >= 0.0 && r <= l.size.0 as f32 && b <= l.size.1 as f32;
                        assert!(inside, "{design:?} {font}: {x} {y} {r} {b} fuera de {:?}", l.size);
                    }
                }
            }
        }
    }

    #[test]
    fn it_keeps_the_width_it_is_given() {
        let mut fonts = Fonts::new().unwrap();
        let look = Look { design: Design::Panel, font: 16.0, opacity: 1.0 };
        let wide = layout(&mut fonts, &board("120"), look, 0, (4000, 4000)).unwrap().size;
        assert_eq!(layout(&mut fonts, &board("74"), look, wide.0, (4000, 4000)).unwrap().size, wide);
    }
}
