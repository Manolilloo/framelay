//! Dibujo de la ventana con Direct2D. Las medidas son independientes de la escala de Windows.

use framelay_osd::Fonts;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::Common::*, Direct2D::*, Dxgi::Common::*},
        UI::WindowsAndMessaging::GetClientRect,
    },
    core::Result,
};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn has(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn inset(&self, d: f32) -> Self {
        Self::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }
    pub fn and(&self, o: &Self) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Self::new(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

/// Color `0xRRGGBB` con opacidad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub u32, pub f32);

impl Color {
    pub fn fade(self, k: f32) -> Self {
        Self(self.0, self.1 * k)
    }
    pub fn d2d(self) -> D2D1_COLOR_F {
        let c = |n: u32| (self.0 >> n & 255) as f32 / 255.0;
        D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: self.1 }
    }
}

pub const BACK: Color = Color(0x08090b, 1.0);
pub const INK: Color = Color(0xf6f7f9, 1.0);
pub const SOFT: Color = Color(0xa2a7b2, 1.0);
pub const FAINT: Color = Color(0x9298a5, 1.0);
pub const EDGE: Color = Color(0xffffff, 0.09);
pub const FILL: Color = Color(0xffffff, 0.07);
pub const ACCENT: Color = Color(0xff6a45, 1.0);

/// Grano casi invisible: sin él, un degradado tan oscuro se ve a franjas.
fn grain(rt: &ID2D1HwndRenderTarget) -> Result<ID2D1BitmapBrush> {
    const SIDE: u32 = 128;
    let mut dice = 7u32;
    let noise = (0..SIDE * SIDE).flat_map(|_| {
        dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
        // Blanco con opacidad de 0 a 3 sobre 255, ya multiplicado.
        [(dice >> 30) as u8; 4]
    });
    let noise: Vec<u8> = noise.collect();
    let p = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        ..Default::default()
    };
    let tile = D2D1_BITMAP_BRUSH_PROPERTIES {
        extendModeX: D2D1_EXTEND_MODE_WRAP,
        extendModeY: D2D1_EXTEND_MODE_WRAP,
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    };
    // SAFETY: los datos cubren la imagen entera.
    unsafe {
        let b = rt.CreateBitmap(D2D_SIZE_U { width: SIDE, height: SIDE }, Some(noise.as_ptr().cast()), SIDE * 4, &p)?;
        rt.CreateBitmapBrush(&b, Some(&tile), None)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

struct Target {
    rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    glow: ID2D1RadialGradientBrush,
    grain: ID2D1BitmapBrush,
}

pub struct Canvas {
    pub fonts: Fonts,
    pub d2d: ID2D1Factory,
    hwnd: HWND,
    software: bool,
    target: Option<Target>,
    round: ID2D1StrokeStyle,
    /// Zona de recorte vigente, para no ofrecer clics fuera de ella.
    pub clip: Option<Rect>,
}

impl Canvas {
    pub fn new(hwnd: HWND, software: bool) -> Result<Self> {
        // SAFETY: fábrica usada solo desde este hilo.
        let (d2d, round) = unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let p = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 1.0,
                ..Default::default()
            };
            let round = d2d.CreateStrokeStyle(&p, None)?;
            (d2d, round)
        };
        Ok(Self { fonts: Fonts::new()?, d2d, hwnd, software, target: None, round, clip: None })
    }

    fn pixels(&self) -> D2D_SIZE_U {
        let mut r = RECT::default();
        // SAFETY: ventana propia y estructura local.
        let _ = unsafe { GetClientRect(self.hwnd, &mut r) };
        D2D_SIZE_U { width: r.right.max(1) as u32, height: r.bottom.max(1) as u32 }
    }

    /// Suelta lo que ocupa memoria gráfica. Se rehace solo al volver a dibujar.
    pub fn release(&mut self) {
        self.target = None;
    }

    /// Dibuja la ventana entera. Si el driver se reinicia, se rehace en la siguiente pasada.
    /// `false` si Windows no ha llegado a mostrarlo: PC bloqueado o con salvapantallas.
    pub fn frame(&mut self, dpi: f32, draw: impl FnOnce(&mut Self, (f32, f32))) -> Result<bool> {
        let size = self.pixels();
        if self.target.is_none() {
            let p = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: if self.software { D2D1_RENDER_TARGET_TYPE_SOFTWARE } else { D2D1_RENDER_TARGET_TYPE_DEFAULT },
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let w = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: size,
                presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
            };
            let stop = |position, c: u32| D2D1_GRADIENT_STOP { position, color: Color(c, 1.0).d2d() };
            // SAFETY: ventana propia; recursos creados en el mismo destino.
            unsafe {
                let rt = self.d2d.CreateHwndRenderTarget(&p, &w)?;
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let brush = rt.CreateSolidColorBrush(&INK.d2d(), None)?;
                let stops = [stop(0.0, 0x1c212b), stop(0.46, 0x0f1116), stop(0.85, 0x08090b)];
                let stops = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                let glow =
                    rt.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES::default(), None, &stops)?;
                let grain = grain(&rt)?;
                self.target = Some(Target { rt, brush, glow, grain });
            }
        }
        let Some(t) = &self.target else { return Ok(false) };
        // SAFETY: EndDraw siempre tras BeginDraw.
        unsafe {
            let now = t.rt.GetPixelSize();
            if (now.width, now.height) != (size.width, size.height) {
                t.rt.Resize(&size)?;
            }
            t.rt.SetDpi(dpi, dpi);
            t.rt.BeginDraw();
            t.rt.SetTransform(&Matrix3x2::identity());
            let s = t.rt.GetSize();
            draw(self, (s.width, s.height));
            self.clip = None;
            let Some(t) = &self.target else { return Ok(false) };
            let r = t.rt.EndDraw(None, None);
            let seen = !t.rt.CheckWindowState().contains(D2D1_WINDOW_STATE_OCCLUDED);
            if r.is_err() {
                self.target = None;
            }
            r.map(|()| seen)
        }
    }

    pub fn rt(&self) -> Option<&ID2D1HwndRenderTarget> {
        self.target.as_ref().map(|t| &t.rt)
    }

    fn with(&self, c: Color, f: impl FnOnce(&ID2D1HwndRenderTarget, &ID2D1SolidColorBrush)) {
        if let Some(t) = &self.target {
            // SAFETY: pincel propio del mismo destino.
            unsafe { t.brush.SetColor(&c.d2d()) };
            f(&t.rt, &t.brush);
        }
    }

    /// Fondo: casi negro, con una luz fría arriba.
    pub fn backdrop(&self, r: Rect) {
        if let Some(t) = &self.target {
            // SAFETY: recursos del mismo destino.
            unsafe {
                t.glow.SetCenter(Vector2 { X: r.x + r.w * 0.62, Y: r.y });
                t.glow.SetRadiusX(r.w * 0.9);
                t.glow.SetRadiusY(r.h * 0.62);
                t.rt.FillRectangle(&r.d2d(), &t.glow);
                t.rt.FillRectangle(&r.d2d(), &t.grain);
            }
        }
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        // SAFETY: recursos del mismo destino, dentro de una pasada de dibujo.
        self.with(c, |rt, b| unsafe {
            if radius <= 0.0 {
                rt.FillRectangle(&r.d2d(), b);
            } else {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, b);
            }
        });
    }

    pub fn stroke(&self, r: Rect, radius: f32, width: f32, c: Color) {
        let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        // SAFETY: como en `fill`.
        self.with(c, |rt, b| unsafe { rt.DrawRoundedRectangle(&shape, b, width, None) });
    }

    pub fn disc(&self, at: (f32, f32), r: f32, c: Color) {
        self.fill(Rect::new(at.0 - r, at.1 - r, 2.0 * r, 2.0 * r), r, c);
    }

    /// Líneas unidas, con extremos redondeados.
    pub fn lines(&self, points: &[(f32, f32)], width: f32, c: Color) {
        let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        // SAFETY: como en `fill`.
        self.with(c, |rt, b| unsafe {
            for p in points.windows(2) {
                rt.DrawLine(v(p[0]), v(p[1]), b, width, &self.round);
            }
        });
    }

    /// Texto en una línea, con la base en `y`. Devuelve su anchura.
    #[expect(clippy::too_many_arguments, reason = "cada texto se describe en una línea")]
    pub fn text(&mut self, x: f32, y: f32, s: &str, size: f32, weight: u16, c: Color, align: Align) -> f32 {
        let Ok(r) = self.fonts.run(s, size, weight) else { return 0.0 };
        let x = match align {
            Align::Left => x,
            Align::Center => x - r.w / 2.0,
            Align::Right => x - r.w,
        };
        let at = Vector2 { X: x, Y: y - r.base };
        // SAFETY: como en `fill`.
        self.with(c, |rt, b| unsafe { rt.DrawTextLayout(at, &r.layout, b, D2D1_DRAW_TEXT_OPTIONS_NONE) });
        r.w
    }

    pub fn width(&mut self, s: &str, size: f32, weight: u16) -> f32 {
        self.fonts.run(s, size, weight).map_or(0.0, |r| r.w)
    }

    /// Acorta con «…» lo que no quepa.
    pub fn cut(&mut self, s: &str, size: f32, weight: u16, max: f32) -> String {
        if self.width(s, size, weight) <= max {
            return s.to_owned();
        }
        let mut t: Vec<char> = s.chars().collect();
        while t.pop().is_some() {
            let short = format!("{}…", t.iter().collect::<String>().trim_end());
            if self.width(&short, size, weight) <= max {
                return short;
            }
        }
        String::new()
    }

    /// Texto en varias líneas desde `y` (arriba). Devuelve lo que ocupa de alto.
    pub fn paragraph(&mut self, r: (f32, f32, f32), s: &str, size: f32, weight: u16, c: Color) -> f32 {
        let Ok(t) = self.fonts.wrapped(s, size, weight, r.2.max(1.0)) else { return 0.0 };
        let at = Vector2 { X: r.0, Y: r.1 };
        // SAFETY: como en `fill`.
        self.with(c, |rt, b| unsafe { rt.DrawTextLayout(at, &t.layout, b, D2D1_DRAW_TEXT_OPTIONS_NONE) });
        t.h
    }

    /// Curva suave con relleno que se desvanece hacia abajo. Un hueco (`NaN`) la corta.
    pub fn curve(&self, r: Rect, points: &[(f32, f32)], width: f32, fill: f32, c: Color) {
        let Some(t) = &self.target else { return };
        for part in points.split(|p| p.1.is_nan()).filter(|p| p.len() > 1) {
            let _ = self.one_curve(t, r, part, width, fill, c);
        }
    }

    fn one_curve(&self, t: &Target, r: Rect, p: &[(f32, f32)], width: f32, fill: f32, c: Color) -> Result<()> {
        let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        let trace = |s: &ID2D1GeometrySink| {
            for w in p[1..].windows(2) {
                let middle = ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
                let q = D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(w[0]), point2: v(middle) };
                // SAFETY: figura abierta por quien llama.
                unsafe { s.AddQuadraticBezier(&q) };
            }
            // SAFETY: como arriba.
            unsafe { s.AddLine(v(p[p.len() - 1])) };
        };
        // SAFETY: geometría local, cerrada antes de usarse; recursos del mismo destino.
        unsafe {
            if fill > 0.0 {
                let g = self.d2d.CreatePathGeometry()?;
                let s = g.Open()?;
                s.BeginFigure(v((p[0].0, r.bottom())), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(v(p[0]));
                trace(&s);
                s.AddLine(v((p[p.len() - 1].0, r.bottom())));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
                s.Close()?;
                let stop = |position, a| D2D1_GRADIENT_STOP { position, color: c.fade(a).d2d() };
                let stops = [stop(0.0, fill), stop(1.0, 0.0)];
                let stops = t.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                let span =
                    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v((0.0, r.y)), endPoint: v((0.0, r.bottom())) };
                let b = t.rt.CreateLinearGradientBrush(&span, None, &stops)?;
                t.rt.FillGeometry(&g, &b, None);
            }
            let g = self.d2d.CreatePathGeometry()?;
            let s = g.Open()?;
            s.BeginFigure(v(p[0]), D2D1_FIGURE_BEGIN_HOLLOW);
            trace(&s);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            s.Close()?;
            t.brush.SetColor(&c.d2d());
            t.rt.DrawGeometry(&g, &t.brush, width, &self.round);
        }
        Ok(())
    }

    /// Empieza a dibujar solo dentro de `r`. También limita los clics. Devuelve la zona anterior, para
    /// `leave`.
    pub fn enter(&mut self, r: Rect) -> Option<Rect> {
        let inner = self.clip.map_or(r, |b| b.and(&r));
        if let Some(t) = &self.target {
            // SAFETY: se retira en `leave`.
            unsafe { t.rt.PushAxisAlignedClip(&inner.d2d(), D2D1_ANTIALIAS_MODE_ALIASED) };
        }
        self.clip.replace(inner)
    }

    pub fn leave(&mut self, before: Option<Rect>) {
        if let Some(t) = &self.target {
            // SAFETY: pareja de `enter`.
            unsafe { t.rt.PopAxisAlignedClip() };
        }
        self.clip = before;
    }

    /// Varias líneas en una cuadrícula propia, ampliada `k` veces.
    pub fn sketch(&self, at: (f32, f32), k: f32, all: &[&[(f32, f32)]], width: f32, c: Color) {
        for l in all {
            self.lines(&l.iter().map(|p| (at.0 + p.0 * k, at.1 + p.1 * k)).collect::<Vec<_>>(), width, c);
        }
    }
}
