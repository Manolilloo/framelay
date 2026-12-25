//! Dónde va el overlay y si debe verse. Lógica pura.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn size(&self) -> (i32, i32) {
        (self.right - self.left, self.bottom - self.top)
    }

    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let r = Rect {
            left: self.left.max(o.left),
            top: self.top.max(o.top),
            right: self.right.min(o.right),
            bottom: self.bottom.min(o.bottom),
        };
        (r.left < r.right && r.top < r.bottom).then_some(r)
    }
}

/// Sitio elegido: fracción del hueco libre, de 0 a 1, y margen mínimo con los bordes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub at: (f32, f32),
    pub offset: [i32; 2],
    /// Sin margen en los bordes que toque.
    pub stuck: bool,
}

/// Escala de Windows.
pub fn scale(dpi: u32) -> f32 {
    dpi.max(48) as f32 / 96.0
}

/// Esquina superior izquierda. Si no cabe entero, manda el principio del texto.
pub fn position(area: Rect, size: (i32, i32), s: Spot, dpi: u32) -> (i32, i32) {
    let along = |total: i32, own: i32, at: f32, gap: i32| {
        // Centrado, el margen no cuenta: solo separa de los bordes.
        let flush = s.stuck && (at <= 0.0 || at >= 1.0);
        let gap = if flush { 0.0 } else { (gap as f32 * scale(dpi)).round() };
        let v = gap + (total as f32 - own as f32 - 2.0 * gap) * at.clamp(0.0, 1.0);
        (v.round() as i32).min(total - own).max(0)
    };
    let (w, h) = area.size();
    (area.left + along(w, size.0, s.at.0, s.offset[0]), area.top + along(h, size.1, s.at.1, s.offset[1]))
}

/// Entre dos medidas: sale rápido y frena al llegar. `t`, de 0 a 1.
pub fn between(from: i32, to: i32, t: f32) -> i32 {
    let ease = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4);
    (from as f32 + (to - from) as f32 * ease).round() as i32
}

/// Situación de la ventana del juego.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Situation {
    pub game: bool,
    pub foreground: bool,
    pub minimized: bool,
    /// Otra ventana normal tapa el sitio del overlay.
    pub covered: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Screen {
    pub full: Rect,
    /// Sin la barra de tareas.
    pub work: Rect,
    pub dpi: u32,
}

/// Lo que hay en pantalla en un instante.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scene {
    /// El monitor de la aplicación o, si no tiene ventana, el principal.
    pub screen: Screen,
    /// Otro monitor, si hay que salir del suyo.
    pub other: Option<Screen>,
    pub window: bool,
    /// Interior de la ventana. Falta si está minimizada.
    pub client: Option<Rect>,
    pub minimized: bool,
    pub game: bool,
    pub foreground: bool,
}

/// Dónde se dibuja.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub area: Rect,
    pub dpi: u32,
    pub monitor: Rect,
    pub situation: Situation,
}

/// `size`: tamaño del overlay, si ya se conoce. `covered`: si otra ventana tapa un punto.
pub fn choose(s: &Scene, size: Option<(i32, i32)>, spot: Spot, covered: impl Fn((i32, i32)) -> bool) -> Place {
    if let Some(m) = s.other {
        return Place { area: m.work, dpi: m.dpi, monitor: m.full, situation: Situation::default() };
    }
    let m = s.screen;
    let inside = s.client.filter(|_| s.game && !s.minimized).and_then(|r| r.intersect(&m.full));
    let area = inside.unwrap_or(m.work);
    // Donde irá ahora, no donde estaba: el juego puede haberse movido con el overlay oculto.
    let center = size.map(|z| {
        let at = position(area, z, spot, m.dpi);
        (at.0 + z.0 / 2, at.1 + z.1 / 2)
    });
    let situation = Situation {
        game: s.game && s.window,
        foreground: s.foreground,
        minimized: s.minimized,
        covered: center.is_some_and(covered),
    };
    Place { area, dpi: m.dpi, monitor: m.full, situation }
}

/// Motivo para no mostrarlo, o `None` si debe verse.
pub fn hidden(s: Situation) -> Option<&'static str> {
    match s {
        // Con el juego delante nunca se oculta: una falsa alarma sería peor.
        Situation { game: false, .. } | Situation { foreground: true, .. } => None,
        Situation { minimized: true, .. } => Some("el juego está minimizado"),
        Situation { covered: true, .. } => Some("otra ventana tapa el juego"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { left: 2560, top: -100, right: 4480, bottom: 980 };

    const TOP_LEFT: Spot = Spot { at: (0.0, 0.0), offset: [16, 10], stuck: false };
    const BOTTOM_RIGHT: Spot = Spot { at: (1.0, 1.0), offset: [16, 10], stuck: false };

    fn at(x: f32, y: f32, size: (i32, i32), dpi: u32) -> (i32, i32) {
        position(AREA, size, Spot { at: (x, y), offset: [16, 10], stuck: false }, dpi)
    }

    #[test]
    fn every_corner_on_a_second_monitor_with_scaling() {
        let s = (200, 100);
        assert_eq!(at(0.0, 0.0, s, 96), (2576, -90));
        assert_eq!(at(1.0, 1.0, s, 96), (4264, 870));
        assert_eq!(at(0.5, 0.0, s, 96), (3420, -90));
        assert_eq!(at(1.0, 0.5, s, 96), (4264, 390));
        assert_eq!(at(0.25, 0.0, s, 96), (2998, -90), "cualquier punto intermedio");
        assert_eq!(at(0.0, 0.0, s, 144), (2584, -85), "el margen crece con la escala");
    }

    fn screen(left: i32, top: i32, w: i32, h: i32, dpi: u32) -> Screen {
        let full = Rect { left, top, right: left + w, bottom: top + h };
        Screen { full, work: Rect { bottom: full.bottom - 48, ..full }, dpi }
    }

    /// Un juego que ocupa toda la pantalla.
    fn game(s: Screen) -> Scene {
        Scene { screen: s, window: true, client: Some(s.full), game: true, foreground: true, ..Default::default() }
    }

    #[test]
    fn any_resolution_scaling_and_monitor_layout() {
        for (left, top) in [(0, 0), (-1920, 0), (2560, -300), (313, -1080)] {
            for (w, h) in [(3840, 2160), (2560, 1440), (1920, 1080), (1280, 720), (800, 600), (1080, 1920)] {
                for dpi in [96, 120, 144, 192] {
                    let s = screen(left, top, w, h, dpi);
                    for (x, y) in [(0.0, 0.0), (0.5, 0.0), (1.0, 0.3), (0.13, 1.0), (1.0, 1.0)] {
                        let o = Spot { at: (x, y), offset: [16, 16], stuck: false };
                        let p = choose(&game(s), None, o, |_| false);
                        let k = scale(dpi);
                        let size = ((250.0 * k) as i32, (200.0 * k) as i32);
                        let (x, y) = super::position(p.area, size, o, p.dpi);
                        let (r, b) = (x + size.0, y + size.1);
                        assert_eq!((p.area, p.monitor), (s.full, s.full));
                        assert!(
                            x >= left && y >= top && r <= left + w.max(size.0) && b <= top + h.max(size.1),
                            "{o:?} en {w}x{h} a {dpi}: {x},{y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn changing_resolution_or_unplugging_a_monitor() {
        let (o, no) = (BOTTOM_RIGHT, |_| false);
        let (big, small) = (screen(0, 0, 2560, 1440, 96), screen(0, 0, 1280, 720, 96));
        // Windows ya ha cambiado de resolución, pero la ventana aún tiene el tamaño anterior.
        let late = Scene { screen: small, ..game(big) };
        assert_eq!(choose(&late, None, o, no).area, small.full);
        // El monitor del juego ha desaparecido y su ventana sigue fuera de la pantalla.
        let lost = Scene { screen: big, ..game(screen(5000, 0, 1920, 1080, 96)) };
        assert_eq!(choose(&lost, None, o, no).area, big.work);
        // Pantalla exclusiva: va al otro monitor mientras exista.
        let second = screen(2560, 0, 1920, 1080, 144);
        let p = choose(&Scene { other: Some(second), ..game(big) }, Some((9, 9)), o, |_| true);
        assert_eq!((p.monitor, p.dpi, hidden(p.situation)), (second.full, 144, None));
        assert_eq!(choose(&game(big), None, o, no).monitor, big.full);
    }

    #[test]
    fn windows_that_do_not_fill_the_screen() {
        let (o, s) = (TOP_LEFT, screen(0, 0, 1920, 1080, 96));
        let r = Rect { left: 1500, top: 100, right: 2500, bottom: 700 };
        let p = choose(&Scene { client: Some(r), ..game(s) }, None, o, |_| false);
        assert_eq!(p.area, Rect { right: 1920, ..r }, "solo la parte que se ve");
        // Una aplicación normal no lleva el overlay dentro: va a la zona libre del monitor.
        let app = Scene { game: false, client: Some(r), ..game(s) };
        assert_eq!(choose(&app, Some((9, 9)), o, |_| true).area, s.work);
        assert_eq!(hidden(choose(&app, Some((9, 9)), o, |_| true).situation), None);
        let back = Scene { foreground: false, ..game(s) };
        let seen = std::cell::Cell::new((0, 0));
        let p = choose(&back, Some((100, 50)), o, |at| {
            seen.set(at);
            true
        });
        assert_eq!((seen.get(), hidden(p.situation).is_some()), ((66, 35), true), "se mira en su centro");
        let min = Scene { minimized: true, client: None, foreground: false, ..game(s) };
        assert!(hidden(choose(&min, None, o, |_| false).situation).is_some());
    }

    #[test]
    fn stuck_to_the_edge_it_touches_and_only_to_that_one() {
        let at = |x, y| position(AREA, (200, 100), Spot { at: (x, y), offset: [16, 10], stuck: true }, 96);
        assert_eq!(at(0.5, 0.0), (3420, AREA.top), "arriba, sin margen");
        assert_eq!(at(1.0, 0.04), (AREA.right - 200, -90 + 38), "a la derecha; en vertical, el margen de siempre");
        assert_eq!(at(0.0, 1.0), (AREA.left, AREA.bottom - 100));
    }

    #[test]
    fn it_opens_without_overshooting() {
        let steps: Vec<i32> = (0..=10).map(|i| between(49, 97, i as f32 / 10.0)).collect();
        assert_eq!((steps[0], steps[10], between(97, 49, 7.0)), (49, 97, 49));
        assert!(steps.is_sorted() && steps[3] > 80, "{steps:?}");
    }

    #[test]
    fn it_never_leaves_the_area() {
        for (x, y) in [(0.0, 0.0), (0.5, 1.0), (1.0, 1.0), (0.0, 0.5), (9.0, -9.0)] {
            assert_eq!(at(x, y, (5000, 5000), 96), (AREA.left, AREA.top), "{x} {y}");
            let (a, b) = at(x, y, (1910, 1075), 96);
            assert!(a >= AREA.left && b >= AREA.top && a + 1910 <= AREA.right && b + 1075 <= AREA.bottom);
        }
    }

    #[test]
    fn when_it_hides() {
        let s = Situation { game: true, ..Default::default() };
        assert_eq!(hidden(s), None, "en segundo plano pero a la vista");
        assert!(hidden(Situation { minimized: true, ..s }).is_some());
        assert!(hidden(Situation { covered: true, ..s }).is_some());
        assert_eq!(hidden(Situation { covered: true, foreground: true, ..s }), None);
        assert_eq!(hidden(Situation { covered: true, minimized: true, ..Default::default() }), None);
        assert_eq!(AREA.intersect(&Rect { left: 0, top: 0, right: 100, bottom: 100 }), None);
    }
}
