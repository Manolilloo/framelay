//! Pantalla del overlay: lo que se ve aquí lo dibuja el mismo código que en el juego.

use crate::{
    app::{App, OFFER},
    canvas::*,
    config::GLOBAL,
    scene::SKIES,
    ui::*,
};
use framelay_osd::{Board, Design, Look, Row, layout, paint};
use serde::Deserialize;
use serde_json::json;
use windows::{Win32::Graphics::Direct2D::ID2D1RenderTarget, core::Interface};

/// Los ocho sitios, por filas. El centro taparía el juego.
pub const ANCHORS: [&str; 9] =
    ["top-left", "top", "top-right", "left", "", "right", "bottom-left", "bottom", "bottom-right"];
const MARGIN: f32 = 24.0;
const OPTIONS: f32 = 312.0;

/// Dónde queda la esquina del overlay dentro de la escena.
fn corner(anchor: &str, scene: Rect, size: (f32, f32)) -> (f32, f32) {
    let place = |first: &str, last: &str, from: f32, room: f32, size: f32| {
        if anchor.contains(first) {
            from + MARGIN
        } else if anchor.contains(last) {
            from + room - size - MARGIN
        } else {
            from + (room - size) / 2.0
        }
    };
    (place("left", "right", scene.x, scene.w, size.0), place("top", "bottom", scene.y, scene.h, size.1))
}

/// Cifras de muestra para lo que solo existe con un juego abierto. La pantalla lo advierte.
fn sample(metric: &str) -> Option<Row> {
    let (value, unit) = match metric {
        "Performance.FPS" => (144.0, "frames_per_second"),
        "Performance.FPS.Low1" => (112.0, "frames_per_second"),
        "Performance.FPS.Low01" => (96.0, "frames_per_second"),
        "Performance.FPS.Average" => (138.0, "frames_per_second"),
        "Performance.Frametime" => (6.9, "millisecond"),
        _ => return None,
    };
    let s = json!({ "metric": metric, "category": "performance", "device": "app", "unit": unit, "status": "valid", "value": value });
    Row::deserialize(json!({ "label": metric, "request": metric, "sensor": s })).ok()
}

impl App {
    /// Filas de la vista previa, y si alguna es de muestra.
    fn preview(&self) -> (Vec<Row>, bool) {
        let mut example = false;
        let rows = self.rows.iter().map(|r| match sample(r.metric()) {
            Some(s) if r.number().is_none() => {
                example = true;
                s
            }
            _ => r.clone(),
        });
        (rows.collect(), example)
    }

    pub fn overlay(&mut self, ui: &mut Ui, r: Rect) {
        let scene = Rect::new(r.x + 44.0, r.y + 12.0, r.w - 88.0 - OPTIONS - 28.0, r.h - 12.0 - 40.0);
        self.stage(ui, scene);
        let column = Rect::new(scene.right() + 28.0, r.y, OPTIONS + 44.0, r.h);
        let scroll = self.scroll;
        let end = ui.c.clipped(column, |c| {
            // La columna se desplaza entera; lo que sale por arriba deja de poder pulsarse.
            let mut inner = Ui {
                c,
                hits: std::mem::take(&mut ui.hits),
                hover: ui.hover.clone(),
                down: ui.down.clone(),
                focus: ui.focus.clone(),
            };
            let end = self.options(&mut inner, (column.x + 4.0, column.y + 12.0 - scroll), OPTIONS - 4.0);
            ui.hits = inner.hits;
            end
        });
        self.overflow = end + scroll + 40.0 - column.bottom();
        self.scroll = scroll.min(self.overflow.max(0.0));
    }

    fn stage(&mut self, ui: &mut Ui, r: Rect) {
        self.editor.scene = r;
        self.scenery.paint(ui.c, r, self.editor.sky);
        let scope = self.editor.scope.clone();
        let design = Design::named(self.config.get(&scope, "style.design").as_str().unwrap_or_default());
        let (rows, example) = self.preview();
        let mut board = Board::new(&rows, design);
        if self.config.get(&scope, "graphs.enabled") == &json!(true) {
            // Con un juego abierto se verán sus fotogramas; aquí, un ritmo de muestra con un tirón.
            let wave = (0..160).map(|i| if i == 118 { 15.0 } else { 6.9 + ((i * 37 % 11) as f32 - 5.0) * 0.13 });
            board.frames = Some(wave.collect());
        }
        if board.is_empty() {
            self.editor.osd = Rect::default();
            return;
        }
        let real = (self.config.number(&scope, "overlay.font_size", 16.0) * self.slider_value(Slider::Scale)) as f32;
        let opacity = self.slider_value(Slider::Opacity) as f32;
        let room = ((r.w - 2.0 * MARGIN) as i32, (r.h - 2.0 * MARGIN) as i32);
        let mut look = Look { design, font: real, opacity };
        let mut done = layout(&mut ui.c.fonts, &board, look, 0, (9000, 9000));
        // En una ventana pequeña se encoge para verse entero.
        for _ in 0..3 {
            let Ok(l) = &done else { return };
            let fit = (room.0 as f32 / l.size.0 as f32).min(room.1 as f32 / l.size.1 as f32);
            if fit >= 1.0 {
                break;
            }
            look.font = (look.font * fit * 0.99).max(4.0);
            done = layout(&mut ui.c.fonts, &board, look, 0, (9000, 9000));
        }
        let Ok(l) = done else { return };
        let size = (l.size.0 as f32, l.size.1 as f32);
        let anchor = self.config.get(&scope, "overlay.position").as_str().unwrap_or("top-left").to_owned();
        let at = self.editor.drag.map_or_else(|| corner(&anchor, r, size), |d| d.0);
        let at = (at.0.round(), at.1.round());
        self.editor.osd = Rect::new(at.0, at.1, size.0, size.1);
        ui.c.clipped(r, |c| {
            if let Some(rt) = c.rt().and_then(|rt| rt.cast::<ID2D1RenderTarget>().ok()) {
                let _ = paint(&rt, &l, at);
            }
        });
        let t = ui.tap(self.editor.osd, 18.0, Act::Osd);
        if t.hover || self.editor.drag.is_some() {
            ui.c.stroke(self.editor.osd.inset(-3.0), 20.0, 1.5, Color(0xffffff, 0.55));
        }
        let mut notes = vec![];
        if example {
            notes.push("FPS de ejemplo: los reales salen al abrir un juego");
        } else if board.frames.is_some() {
            notes.push("El ritmo de fotogramas es de ejemplo");
        }
        if look.font < real - 0.5 {
            notes.push("En el juego se verá más grande");
        }
        // Al otro lado del overlay, para no taparlo.
        let y = if anchor.contains("bottom") { r.y + 36.0 } else { r.bottom() - 20.0 };
        for (k, n) in notes.iter().enumerate() {
            let y = if anchor.contains("bottom") { y + k as f32 * 36.0 } else { y - k as f32 * 36.0 };
            let w = ui.c.width(n, 14.0, 450) + 24.0;
            ui.c.fill(Rect::new(r.right() - 16.0 - w, y - 20.0, w, 30.0), 15.0, Color(0x08090b, 0.72));
            ui.right(r.right() - 28.0, y, n, 14.0, 450, INK);
        }
    }

    fn options(&mut self, ui: &mut Ui, at: (f32, f32), w: f32) -> f32 {
        const GAP: f32 = 28.0;
        let (x, mut y) = at;
        let scope = self.editor.scope.clone();
        let names: Vec<String> = self.config.names().map(str::to_owned).collect();
        if names.is_empty() {
            return y;
        }
        let title = |ui: &mut Ui, y: &mut f32, s: &str| {
            ui.heading(x, *y, s);
            *y += 28.0;
        };
        if names.len() > 1 {
            title(ui, &mut y, "Para qué juego");
            let label = |n: &String| if n == GLOBAL { "Todos".into() } else { n.clone() };
            let items = names.iter().map(|n| (label(n), *n == scope, Act::Scope(n.clone()))).collect();
            y += ui.chips((x, y), w, items);
            if !self.own_look().is_empty() {
                y += 9.0;
                y += ui.chips((x, y), w, vec![("Usar lo mismo que en todos".into(), false, Act::Inherit)]);
            }
            y += GAP;
        }
        title(ui, &mut y, "Diseño");
        let design = Design::named(self.config.get(&scope, "style.design").as_str().unwrap_or_default());
        let items = Design::ALL.iter().map(|d| (d.2.to_owned(), d.0 == design, Act::Design(d.1))).collect();
        y += ui.chips((x, y), w, items) + GAP;
        if design == Design::Panel {
            ui.heading(x, y, "Ritmo de fotogramas");
            ui.switch(x + w, y + 9.0, self.config.get(&scope, "graphs.enabled") == &json!(true), Act::Frames);
            y += 18.0 + GAP;
        }
        title(ui, &mut y, "Posición");
        let anchor = self.config.get(&scope, "overlay.position").as_str().unwrap_or("top-left").to_owned();
        let cell = (w - 14.0) / 3.0;
        for (k, a) in ANCHORS.into_iter().enumerate().filter(|a| !a.1.is_empty()) {
            let b = Rect::new(x + (k % 3) as f32 * (cell + 7.0), y + (k / 3) as f32 * 45.0, cell, 38.0);
            let t = ui.tap(b, 10.0, Act::Anchor(a));
            let fill = if a == anchor { INK } else { FILL.fade(if t.hover { 2.0 } else { 1.0 }) };
            ui.c.fill(b, 10.0, fill);
        }
        y += 3.0 * 45.0 - 7.0 + GAP;
        for (s, name) in [(Slider::Scale, "Tamaño"), (Slider::Opacity, "Fondo")] {
            let ((lo, hi), v) = (self.slider_range(s), self.slider_value(s));
            ui.heading(x, y, name);
            ui.right(x + w, y + 14.0, &format!("{:.0} %", v * 100.0), 15.0, 400, SOFT);
            ui.slider(Rect::new(x, y + 24.0, w, 28.0), ((v - lo) / (hi - lo)) as f32, s);
            y += 52.0 + GAP - 6.0;
        }
        let pages = self.config.pages(&scope);
        let tab = self.editor.tab.min(pages.len().saturating_sub(1));
        title(ui, &mut y, "Páginas");
        let mut items: Vec<_> = pages.iter().enumerate().map(|(i, p)| (p.0.clone(), i == tab, Act::Tab(i))).collect();
        items.push(("Añadir".into(), false, Act::AddTab));
        if pages.len() > 1 {
            items.push(("Quitar esta".into(), false, Act::RemoveTab));
        }
        y += ui.chips((x, y), w, items) + GAP;
        let metrics = pages.get(tab).map_or(&[][..], |p| &p.1);
        if design == Design::Fps {
            y += ui.c.paragraph(
                (x, y, w),
                "Este diseño solo enseña los FPS. Lo demás se conserva para los otros.",
                15.0,
                400,
                SOFT,
            );
            y += GAP;
        } else {
            for (group, list) in OFFER {
                let base = |m: &str| m.split('@').next().unwrap_or_default().to_owned();
                let on = |m: &str| metrics.iter().any(|x| x == m);
                let able = |m: &str| self.possible.as_ref().is_none_or(|p| p.contains(&base(m)));
                // Lo que este equipo no sabe medir no se ofrece, pero lo ya puesto se puede quitar.
                let items: Vec<_> = list
                    .iter()
                    .filter(|m| able(m.0) || on(m.0))
                    .map(|(m, label)| ((*label).to_owned(), on(m), Act::Metric(m)))
                    .collect();
                if !items.is_empty() {
                    title(ui, &mut y, group);
                    y += ui.chips((x, y), w, items) + GAP;
                }
            }
            let offered = |m: &String| OFFER.iter().any(|g| g.1.iter().any(|o| o.0 == m));
            let more = metrics.iter().filter(|m| !offered(m)).count();
            if more > 0 {
                let t = format!("Y {more} más que están escritas en el archivo de configuración.");
                y += ui.c.paragraph((x, y - 10.0, w), &t, 15.0, 400, SOFT) + GAP - 10.0;
            }
        }
        title(ui, &mut y, "Probar sobre");
        let items = SKIES.iter().enumerate().map(|(i, s)| (s.to_string(), i == self.editor.sky, Act::Sky(i))).collect();
        y + ui.chips((x, y), w, items)
    }

    pub fn grab(&mut self, p: (f32, f32)) {
        let o = self.editor.osd;
        self.editor.drag = Some(((o.x, o.y), (p.0 - o.x, p.1 - o.y)));
    }

    pub fn drag(&mut self, p: (f32, f32)) {
        if let Some((at, held)) = &mut self.editor.drag {
            *at = (p.0 - held.0, p.1 - held.1);
        }
    }

    /// Al soltarlo va al sitio más cercano.
    pub fn drop_osd(&mut self) {
        let Some((at, _)) = self.editor.drag.take() else { return };
        let e = &self.editor;
        let far = |a: &str| {
            let c = corner(a, e.scene, (e.osd.w, e.osd.h));
            (c.0 - at.0).powi(2) + (c.1 - at.1).powi(2)
        };
        let near = ANCHORS.into_iter().filter(|a| !a.is_empty()).min_by(|a, b| far(a).total_cmp(&far(b)));
        if let Some(a) = near
            && self.config.get(&self.editor.scope, "overlay.position") != a
        {
            self.edit("overlay.position", json!(a));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_keep_the_margin() {
        let s = Rect::new(100.0, 50.0, 800.0, 600.0);
        let at = |a| corner(a, s, (200.0, 100.0));
        assert_eq!(at("top-left"), (124.0, 74.0));
        assert_eq!(at("bottom-right"), (676.0, 526.0));
        assert_eq!(at("top"), (400.0, 74.0));
        assert_eq!(at("left"), (124.0, 300.0));
    }

    #[test]
    fn only_what_needs_a_game_has_an_example() {
        assert_eq!(sample("Performance.FPS").and_then(|r| r.number()), Some(144.0));
        assert!(sample("GPU.Temperature.Core").is_none() && sample("CPU.Temperature.Package").is_none());
        for m in OFFER[0].1 {
            assert!(sample(m.0).is_some(), "{}", m.0);
        }
    }
}
