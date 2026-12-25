//! Galería: con qué diseño se empieza. Cada muestra la dibuja el mismo código que en el juego.

use crate::{
    app::App,
    canvas::*,
    editor::{preview, sample, wave},
    ui::*,
};
use framelay_osd::{Advice, Design, Feed, Keep, Kind, PRESETS, Piece, layout, paint};
use serde_json::json;
use std::collections::HashMap;
use windows::{Win32::Graphics::Direct2D::ID2D1RenderTarget, core::Interface};

const FRAMES: &str = "Performance.Frametime";
const GAP: f32 = 18.0;
/// Lo que hay bajo cada muestra: su nombre y una línea.
const FOOT: f32 = 62.0;

/// Qué tiene cada uno, en el orden de `PRESETS`.
const HINTS: [&str; PRESETS.len()] = [
    "Lo justo, en un panel pequeño",
    "Todo lo que se puede medir",
    "Una línea fina, arriba",
    "Una cifra y nada más",
    "La línea de cada fotograma corre hasta la cifra",
    "Pegada arriba; se abre sola si algo va al límite",
    "Gráfica, procesador y VRAM de reojo",
    "Rótulo de retransmisión, para directos",
    "Fichas sueltas, con los FPS en color",
    "Cuentarrevoluciones con la marca del 1 % low",
    "Columnas que cambian de color al llenarse",
    "Sin caja y con un color por componente",
];

/// Todo lo que enseñan las muestras, para que salgan con datos de este equipo.
pub fn showroom() -> Vec<String> {
    let pieces = PRESETS.iter().filter_map(|p| Design::preset(p.0)).flat_map(|d| d.pieces).collect();
    Design { pieces, ..Design::default() }.needs()
}

impl App {
    /// Abre o cierra la galería.
    pub fn browse(&mut self, open: bool) {
        self.editor.gallery = open;
        self.editor.draft.chosen = None;
        self.changed();
    }

    /// Añade el elegido. El último es un panel en blanco.
    pub fn start(&mut self, i: usize) {
        let base = self.base();
        self.editor.gallery = false;
        match PRESETS.get(i).and_then(|p| Some((p.1, Design::read(&json!(p.0), &base)?))) {
            Some((name, d)) => {
                self.add_sheet(name, d);
                self.say("Añadido. Pulsa cualquier parte para cambiarla");
            }
            None => {
                self.add_sheet("Mi diseño", Design { pieces: vec![Piece::new(Kind::Big)], ..base });
                self.say("Diseño nuevo. Arrastra las piezas que quieras");
            }
        }
    }

    pub fn showcase(&mut self, ui: &mut Ui, r: Rect) {
        let scroll = self.scroll;
        let end = ui.inside(Rect::new(r.x - 8.0, r.y - 6.0, r.w + 16.0, r.h + 6.0), |ui| {
            self.samples(ui, Rect { y: r.y - scroll, ..r })
        });
        self.overflow = end + scroll + 24.0 - r.bottom();
        self.scroll = scroll.min(self.overflow.max(0.0));
    }

    /// Devuelve dónde acaba.
    fn samples(&mut self, ui: &mut Ui, r: Rect) -> f32 {
        ui.text(r.x, r.y + 22.0, "Elige con qué empezar", 22.0, 600, INK);
        let note = "Se añade a tus diseños y luego le cambias lo que quieras: datos, colores, tamaño y sitio.";
        let y = r.y + 34.0 + ui.c.paragraph((r.x, r.y + 34.0, r.w), note, 15.0, 400, SOFT) + 18.0;
        let cols = ((r.w + GAP) / (290.0 + GAP)).floor().clamp(1.0, 4.0);
        let w = ((r.w + GAP) / cols - GAP).floor();
        let h = (w * 0.62).round();
        let (rows, _) = preview(&self.rows, &showroom());
        let ms = sample(FRAMES).and_then(|r| r.number()).unwrap_or(7.0) as f32;
        let trails = HashMap::from([(FRAMES.to_owned(), wave(FRAMES, ms))]);
        let feed =
            Feed { rows: &rows, trails: &trails, advice: Advice::Gpu, notice: None, editing: false, charts: true };
        let mut end = y;
        for i in 0..=PRESETS.len() {
            let (col, row) = ((i as f32 % cols), (i as f32 / cols).floor());
            let card = Rect::new(r.x + col * (w + GAP), y + row * (h + FOOT + GAP), w, h);
            end = card.bottom() + FOOT;
            // Lo que no se ve no se dibuja, pero se puede llegar con el teclado.
            let t = ui.tap(card, 20.0, Act::Start(i));
            if ui.c.clip.is_some_and(|c| card.bottom() + FOOT < c.y || card.y > c.bottom()) {
                continue;
            }
            let (name, hint) = match PRESETS.get(i).zip(HINTS.get(i)) {
                Some((p, hint)) => (p.1, *hint),
                None => ("En blanco", "Un panel vacío para montarlo pieza a pieza"),
            };
            if let Some(d) = PRESETS.get(i).and_then(|p| Design::preset(p.0)) {
                self.scenery.paint(ui.c, card, self.editor.sky);
                ui.inside(card, |ui| hang(ui, card, &d, &feed));
            } else {
                ui.c.fill(card, 20.0, FILL);
                let (x, y) = (card.x + w / 2.0, card.y + h / 2.0);
                ui.c.lines(&[(x - 14.0, y), (x + 14.0, y)], 2.0, SOFT);
                ui.c.lines(&[(x, y - 14.0), (x, y + 14.0)], 2.0, SOFT);
            }
            if t.hover {
                ui.c.stroke(card.inset(1.0), 19.0, if t.down { 3.0 } else { 2.0 }, INK);
            }
            ui.text(card.x + 2.0, card.bottom() + 24.0, name, 16.0, 600, INK);
            let hint = ui.c.cut(hint, 14.0, 400, w - 4.0);
            ui.text(card.x + 2.0, card.bottom() + 45.0, &hint, 14.0, 400, SOFT);
        }
        end
    }
}

/// Un diseño colgado en su muestra: centrado, o en el borde al que va pegado.
fn hang(ui: &mut Ui, card: Rect, d: &Design, feed: &Feed) {
    let room = ((card.w - 32.0) as i32, (card.h - 32.0) as i32);
    let d = Design { size: 100.0, ..d.clone() };
    let Ok(l) = layout(&mut ui.c.fonts, &d, feed, 1.0, room, &mut Keep::new()) else { return };
    let [left, top, right, bottom] = d.edges();
    let along = |from: f32, all: f32, own: i32, first: bool, last: bool| match (first, last) {
        (true, _) => from,
        (_, true) => from + all - own as f32,
        _ => (from + (all - own as f32) / 2.0).round(),
    };
    let at = (along(card.x, card.w, l.size.0, left, right), along(card.y, card.h, l.size.1, top, bottom));
    if let Some(rt) = ui.c.rt().and_then(|rt| rt.cast::<ID2D1RenderTarget>().ok()) {
        let _ = paint(&rt, &l, at, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_samples_ask_for_everything_they_show() {
        let all = showroom();
        for (name, _) in PRESETS {
            let d = Design::preset(name).unwrap();
            assert!(d.needs().iter().all(|m| all.contains(m)), "{name}");
        }
    }
}
