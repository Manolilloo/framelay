//! El botón para apoyar el proyecto: una taza al pie del lateral. Solo abre una página en el navegador.

use crate::{app::App, canvas::*, ui::*};
use std::time::{Duration, Instant};

/// La única dirección de donaciones del programa.
pub const PAGE: &str = "https://ko-fi.com/manolilloo";
const LABEL: &str = "Invítame a un café";
/// Se abre como la Isla del overlay.
const OPEN: f32 = 0.25;
/// El vapor da una pasada y se para.
const STEAM: f32 = 0.6;
const AGAIN: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Cup {
    on: bool,
    /// Cuánto estaba abierto al cambiar.
    from: f32,
    /// Cuándo ha cambiado. Sin valor está quieto, y no se vuelve a dibujar por él.
    since: Option<Instant>,
    asked: Option<Instant>,
}

impl Cup {
    /// De 0 (solo la taza) a 1 (con su texto).
    fn open(&self, now: Instant) -> f32 {
        let to = if self.on { 1.0 } else { 0.0 };
        let t = self.since.map_or(1.0, |s| (now - s).as_secs_f32() / OPEN).min(1.0);
        self.from + (to - self.from) * (1.0 - (1.0 - t).powi(3))
    }

    fn aim(&mut self, on: bool, still: bool, now: Instant) {
        if self.on != on {
            self.from = self.open(now);
            (self.on, self.since) = (on, (!still).then_some(now));
        }
        let all = if self.on { STEAM } else { OPEN };
        self.since = self.since.filter(|s| (now - *s).as_secs_f32() < all);
    }

    pub fn moving(&self) -> bool {
        self.since.is_some()
    }

    /// Cuánto crece cada barra de vapor: pasan una tras otra, como los fotogramas.
    fn steam(&self, i: usize, now: Instant) -> f32 {
        let Some(s) = self.since.filter(|_| self.on) else { return 1.0 };
        let t = (((now - s).as_secs_f32() - i as f32 * 0.08) / (STEAM - 0.16)).clamp(0.0, 1.0);
        1.0 + 0.9 * (t * std::f32::consts::TAU).sin() * (1.0 - t)
    }

    /// Dos pulsaciones seguidas, o una tecla mantenida, abren la página una sola vez.
    pub fn ask(&mut self, now: Instant) -> bool {
        self.asked.replace(now).is_none_or(|a| now - a > AGAIN)
    }
}

impl App {
    /// Va encima de la pantalla: al pasar el ratón se abre hacia la derecha con su texto.
    pub fn support(&mut self, ui: &mut Ui, height: f32) {
        const SIDE: f32 = 48.0;
        // Un poco más bajo que ancho: abierto no corta por la mitad la línea de datos que tiene encima.
        const TALL: f32 = 40.0;
        let middle = height - 22.0 - SIDE / 2.0;
        let now = Instant::now();
        // Mientras se arrastra otra cosa por encima no se abre.
        let free = ui.down.as_ref().is_none_or(|d| *d == Act::Support);
        let on = ui.focus == Some(Act::Support) || free && ui.hover == Some(Act::Support);
        self.cup.aim(on, self.editor.still, now);
        let open = self.cup.open(now);
        let more = ui.c.width(LABEL, 15.0, 450) + 14.0;
        let r = Rect::new(14.0, middle - TALL / 2.0, SIDE + more * open, TALL);
        let t = ui.tap(r, 14.0, Act::Support);
        let r = if t.down { r.inset(1.0) } else { r };
        if open > 0.0 {
            ui.c.fill(r, 14.0, BACK.fade(open));
            ui.c.fill(r, 14.0, FILL.fade(2.0 * open));
        }
        let ink = if on { INK } else { SOFT };
        ui.inside(r, |ui| ui.text(r.x + 46.0, r.y + r.h / 2.0 + 5.3, LABEL, 15.0, 450, INK.fade(open)));
        self.cup_icon(ui.c, (14.0 + 13.5, middle - 10.5), ink, now);
    }

    /// Como los demás del lateral: 21 px y una sola línea. El vapor son fotogramas, con el largo en naranja.
    fn cup_icon(&self, c: &Canvas, at: (f32, f32), ink: Color, now: Instant) {
        const K: f32 = 21.0 / 24.0;
        let body = [(3.5, 11.0), (3.5, 16.0), (4.2, 18.6), (6.0, 20.2), (8.0, 20.7), (11.5, 20.7), (13.5, 20.2)];
        let body = body.into_iter().chain([(15.3, 18.6), (16.0, 16.0), (16.0, 11.0), (3.5, 11.0)]).collect::<Vec<_>>();
        let ear = [(16.0, 12.5), (18.4, 12.5), (20.0, 13.3), (20.5, 14.7), (20.0, 16.1), (18.4, 17.0), (15.8, 17.0)];
        c.sketch(at, K, &[&body, &ear], 1.5, ink);
        for (i, (x, h, color)) in [(6.5, 2.5, ink), (9.75, 5.0, ACCENT), (13.0, 2.5, ink)].into_iter().enumerate() {
            let h = h * self.cup.steam(i, now);
            c.sketch(at, K, &[&[(x, 7.5), (x, 7.5 - h)]], 1.5, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rests_after_a_moment_and_never_moves_without_animations() {
        let (mut c, t) = (Cup::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        c.aim(false, false, t);
        assert!(!c.moving() && c.open(t) == 0.0);
        c.aim(true, false, t);
        assert!(c.moving() && c.open(at(100)) > 0.0);
        // A medio abrir se vuelve atrás desde donde está.
        let half = c.open(at(100));
        c.aim(false, false, at(100));
        assert_eq!(c.open(at(100)), half);
        c.aim(true, false, at(110));
        c.aim(true, false, at(800));
        assert!(!c.moving() && c.open(at(800)) == 1.0 && c.steam(1, at(800)) == 1.0);
        c.aim(false, true, at(900));
        assert!(!c.moving() && c.open(at(900)) == 0.0);
    }

    #[test]
    fn a_double_click_opens_the_page_once() {
        let (mut c, t) = (Cup::default(), Instant::now());
        assert!(c.ask(t));
        assert!(!c.ask(t + Duration::from_millis(200)));
        assert!(c.ask(t + Duration::from_secs(5)));
    }
}
