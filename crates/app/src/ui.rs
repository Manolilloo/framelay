//! Controles propios. Cada pasada vuelve a declarar qué se puede pulsar y dónde.

use crate::canvas::*;
use framelay_osd::Plot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Overlay,
    Games,
    Settings,
    Mail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slider {
    Size,
    Width,
    Opacity,
    Gap,
    Padding,
    Radius,
    PieceSize,
    Height,
    Alert,
    /// Opacidad de las fichas.
    Plate,
}

/// Texto que se puede escribir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Label,
    Title,
    /// Lo que se cuenta al buzón, y quién.
    Message,
    Who,
}

/// Lista de datos desplegada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Main,
    More,
}

/// Una opción del panel o de la pieza elegida. Sin valor: la contraria.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Set {
    Strip(bool),
    Place(f32, f32),
    Back(u32),
    Border,
    Shadow,
    Color(u32),
    Half(bool),
    Plot(Plot),
    Guide(f32),
    Bar,
    Head,
    Only,
    Logo,
    Line,
    Alert,
    Mate,
    Trail,
    Tint,
    Below,
    Stuck,
    Fade,
}

/// Lo que necesita permiso de administrador.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Fps,
    Sensors,
    NoSensors,
}

impl Need {
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Self::Fps => &["setup", "fps"],
            Self::Sensors => &["setup", "sensors"],
            Self::NoSensors => &["setup", "sensors", "off"],
        }
    }
}

/// Órdenes del editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Undo,
    Redo,
    Up,
    Down,
    Duplicate,
    Remove,
    New,
    CopySheet,
    RemoveSheet,
    Factory,
    Share,
    Paste,
    /// Otro color, con el diálogo de Windows.
    Color,
}

/// Todo lo que se puede hacer con el ratón o el teclado.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Go(Page),
    ToggleOverlay,
    /// Serie que ocupa la gráfica grande.
    Hero(usize),
    Timeline,
    Scope(String),
    Tab(usize),
    /// Clase de pieza que se puede añadir.
    Stock(usize),
    /// Las piezas sueltas o las que son un diseño entero.
    Sets(bool),
    /// Un diseño de la galería. El último, en blanco.
    Start(usize),
    /// Pieza puesta en el panel.
    Piece(usize),
    /// El paisaje, el panel y su mando: pulsarlos deja de elegir la pieza.
    Empty,
    Osd,
    Mover,
    Grip,
    Set(Set),
    Do(Do),
    Open(Pick),
    Metric(&'static str),
    Slide(Slider),
    Type(Field),
    Whole(bool),
    Sky(usize),
    Inherit,
    CreateActive,
    ChooseGame,
    Visible(String),
    Customize(String),
    Remove(String),
    Hotkey(String),
    Refresh(Option<u64>),
    Source(String),
    /// Pide a Windows un permiso, tras explicarlo.
    Setup(Need),
    AutoUpdate,
    Update,
    Report,
    /// Abre en el navegador la página de donaciones.
    Support,
    /// Lo que se escribe es una idea, no un fallo.
    Idea(bool),
    Send,
    Launch,
    Quit,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub rect: Rect,
    /// Parte visible de una lista desplazable.
    pub clip: Option<Rect>,
    pub act: Act,
}

impl Hit {
    pub fn has(&self, p: (f32, f32)) -> bool {
        self.rect.has(p) && self.clip.is_none_or(|c| c.has(p))
    }
}

/// Cómo está un control en este momento.
#[derive(Clone, Copy, Default)]
pub struct Touch {
    pub hover: bool,
    pub down: bool,
}

pub struct Ui<'a> {
    pub c: &'a mut Canvas,
    pub hits: Vec<Hit>,
    pub hover: Option<Act>,
    pub down: Option<Act>,
    /// Solo si se está usando el teclado.
    pub focus: Option<Act>,
}

pub const CHIP: f32 = 36.0;

impl Ui<'_> {
    pub fn tap(&mut self, rect: Rect, radius: f32, act: Act) -> Touch {
        let hover = self.hover.as_ref() == Some(&act);
        let down = hover && self.down.as_ref() == Some(&act);
        if self.focus.as_ref() == Some(&act) {
            self.c.stroke(rect.inset(-4.0), radius + 4.0, 2.0, INK);
        }
        self.hits.push(Hit { rect, clip: self.c.clip, act });
        Touch { hover, down }
    }

    pub fn text(&mut self, x: f32, y: f32, s: &str, size: f32, weight: u16, c: Color) -> f32 {
        self.c.text(x, y, s, size, weight, c, Align::Left)
    }

    pub fn right(&mut self, x: f32, y: f32, s: &str, size: f32, weight: u16, c: Color) -> f32 {
        self.c.text(x, y, s, size, weight, c, Align::Right)
    }

    /// Botón con texto. Devuelve su anchura.
    pub fn button(&mut self, x: f32, y: f32, label: &str, on: bool, act: Act) -> f32 {
        let w = self.c.width(label, 15.0, 450) + 30.0;
        self.button_in(Rect::new(x, y, w, CHIP), label, on, act);
        w
    }

    pub fn button_in(&mut self, r: Rect, label: &str, on: bool, act: Act) {
        let t = self.tap(r, r.h / 2.0, act);
        // Al pulsar se hunde un poco: la respuesta se nota al instante.
        let r = if t.down { r.inset(1.0) } else { r };
        let (back, ink) = match (on, t.hover) {
            (true, false) => (INK, BACK),
            (true, true) => (Color(0xffffff, 1.0), BACK),
            (false, true) => (FILL.fade(2.0), INK),
            (false, false) => (FILL, SOFT),
        };
        self.c.fill(r, r.h / 2.0, back);
        self.c.text(r.x + r.w / 2.0, r.y + r.h / 2.0 + 5.3, label, 15.0, 450, ink, Align::Center);
    }

    /// Botones seguidos que pasan a otra línea si no caben. Devuelve el alto ocupado.
    pub fn chips(&mut self, at: (f32, f32), max: f32, items: Vec<(String, bool, Act)>) -> f32 {
        let (mut x, mut y) = at;
        for (label, on, act) in items {
            let label = self.c.cut(&label, 15.0, 450, max - 30.0);
            let w = self.c.width(&label, 15.0, 450) + 30.0;
            if x > at.0 && x + w > at.0 + max + 0.5 {
                (x, y) = (at.0, y + CHIP + 7.0);
            }
            x += self.button(x, y, &label, on, act) + 7.0;
        }
        y + CHIP - at.1
    }

    /// Interruptor de 44×26, con el borde derecho en `right`.
    pub fn switch(&mut self, right: f32, middle: f32, on: bool, act: Act) {
        let r = Rect::new(right - 44.0, middle - 13.0, 44.0, 26.0);
        // Zona de pulsación más cómoda que el dibujo.
        let t = self.tap(r.inset(-5.0), 18.0, act);
        let back = if on { INK } else { Color(0xffffff, if t.hover { 0.24 } else { 0.15 }) };
        self.c.fill(r, 13.0, back);
        let x = if on { r.right() - 13.0 } else { r.x + 13.0 };
        self.c.disc((x, middle), if t.down { 9.0 } else { 10.0 }, if on { BACK } else { INK });
    }

    /// `v` de 0 a 1.
    pub fn slider(&mut self, r: Rect, v: f32, which: Slider) {
        let t = self.tap(r, 10.0, Act::Slide(which));
        let (y, x) = (r.y + r.h / 2.0, r.x + 9.0 + (r.w - 18.0) * v.clamp(0.0, 1.0));
        self.c.fill(Rect::new(r.x, y - 2.0, r.w, 4.0), 2.0, Color(0xffffff, 0.18));
        self.c.fill(Rect::new(r.x, y - 2.0, x - r.x, 4.0), 2.0, INK);
        self.c.disc((x, y), if t.hover { 10.0 } else { 9.0 }, INK);
    }

    /// Opciones en una sola pastilla, de las que solo vale una. Devuelve su anchura.
    pub fn segments(&mut self, x: f32, y: f32, items: Vec<(&str, bool, Act)>) -> f32 {
        let sizes: Vec<f32> = items.iter().map(|i| self.c.width(i.0, 14.0, 450) + 24.0).collect();
        let all = sizes.iter().sum::<f32>() + 6.0;
        self.c.fill(Rect::new(x, y, all, CHIP), CHIP / 2.0, FILL);
        let mut at = x + 3.0;
        for ((label, on, act), w) in items.into_iter().zip(sizes) {
            let r = Rect::new(at, y + 3.0, w, CHIP - 6.0);
            let t = self.tap(r, 15.0, act);
            if on {
                self.c.fill(r, 15.0, INK);
            }
            let ink = match (on, t.hover) {
                (true, _) => BACK,
                (_, true) => INK,
                _ => SOFT,
            };
            self.c.text(at + w / 2.0, y + 23.0, label, 14.0, 450, ink, Align::Center);
            at += w;
        }
        all
    }

    /// Botón redondo con un dibujo hecho de líneas, en una cuadrícula de 20. Apagado no se puede pulsar.
    pub fn icon(&mut self, x: f32, y: f32, lines: &[&[(f32, f32)]], able: bool, act: Act) {
        let r = Rect::new(x, y, CHIP, CHIP);
        let t = if able { self.tap(r, CHIP / 2.0, act) } else { Touch::default() };
        let r = if t.down { r.inset(1.0) } else { r };
        self.c.fill(r, CHIP / 2.0, if t.hover { FILL.fade(2.0) } else { FILL });
        self.c.sketch((x + 8.0, y + 8.0), 1.0, lines, 1.6, if able { INK } else { INK.fade(0.3) });
    }

    /// Dibuja dentro de `r`: lo que se salga ni se ve ni se puede pulsar.
    pub fn inside<T>(&mut self, r: Rect, f: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.c.enter(r);
        let v = f(self);
        self.c.leave(before);
        v
    }

    pub fn heading(&mut self, x: f32, y: f32, s: &str) {
        self.text(x, y + 14.0, s, 15.0, 500, INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_scrolled_away_cannot_be_clicked() {
        let clip = Some(Rect::new(0.0, 100.0, 50.0, 50.0));
        let h = Hit { rect: Rect::new(0.0, 80.0, 50.0, 40.0), clip, act: Act::Report };
        assert!(h.has((10.0, 110.0)) && !h.has((10.0, 90.0)) && !h.has((10.0, 130.0)));
    }
}
