//! Paisaje para probar el overlay. Se dibuja una vez y se guarda como imagen.

use crate::canvas::{Canvas, Color, Rect};
use windows::{
    Win32::Graphics::Direct2D::{Common::*, *},
    core::{Interface, Result},
};
use windows_numerics::Vector2;

pub const SKIES: [&str; 3] = ["Noche", "Atardecer", "Nieve"];

/// Cielo arriba y abajo, astro y montañas de la más lejana a la más cercana.
type Palette = (u32, u32, u32, [u32; 5]);
const PALETTES: [Palette; 3] = [
    (0x0c1530, 0x3d5480, 0xe8efff, [0x31466f, 0x263a5e, 0x1a2a47, 0x101c32, 0x070d1a]),
    (0x39407a, 0xff9e6b, 0xffe3b8, [0xb5688a, 0x7f4a7c, 0x523563, 0x2f2246, 0x150f26]),
    (0x7fb4e2, 0xeef6fc, 0xffffff, [0xc3d6e8, 0xdce8f2, 0xb3c8db, 0xecf3f9, 0xffffff]),
];

type Key = (u32, u32, usize);

#[derive(Default)]
pub struct Scene {
    image: Option<(Key, ID2D1Bitmap, ID2D1RenderTarget)>,
}

/// Azar repetible: el paisaje es siempre el mismo.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0 * 16807 % 2147483647;
        self.0 as f32 / 2147483647.0
    }
}

impl Scene {
    pub fn release(&mut self) {
        self.image = None;
    }

    pub fn paint(&mut self, c: &Canvas, r: Rect, sky: usize) {
        let Some(rt) = c.rt() else { return };
        let Ok(rt) = rt.cast::<ID2D1RenderTarget>() else { return };
        let key = (r.w.max(1.0) as u32, r.h.max(1.0) as u32, sky);
        if self.image.as_ref().is_none_or(|i| i.0 != key || i.2 != rt) {
            self.image = draw(&c.d2d, &rt, r.w, r.h, sky).ok().map(|b| (key, b, rt.clone()));
        }
        let Some((_, image, _)) = &self.image else { return };
        let shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() },
            radiusX: 20.0,
            radiusY: 20.0,
        };
        // SAFETY: imagen y pincel del mismo destino, dentro de una pasada de dibujo.
        unsafe {
            if let Ok(b) = rt.CreateBitmapBrush(image, None, None) {
                b.SetTransform(&windows_numerics::Matrix3x2::translation(r.x, r.y));
                rt.FillRoundedRectangle(&shape, &b);
            }
        }
    }
}

fn draw(d2d: &ID2D1Factory, on: &ID2D1RenderTarget, w: f32, h: f32, sky: usize) -> Result<ID2D1Bitmap> {
    let (top, low, sun, hills) = PALETTES[sky.min(2)];
    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
    let mut dice = Dice(7);
    // SAFETY: recursos locales del mismo destino; EndDraw siempre tras BeginDraw.
    unsafe {
        let size = D2D_SIZE_F { width: w, height: h };
        let rt =
            on.CreateCompatibleRenderTarget(Some(&size), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)?;
        let stops = |list: &[(f32, Color)]| {
            let s: Vec<_> =
                list.iter().map(|(position, c)| D2D1_GRADIENT_STOP { position: *position, color: c.d2d() }).collect();
            rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
        };
        let fade = |a: (f32, u32), b: (f32, u32)| {
            let span = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(0.0, a.0), endPoint: v(0.0, b.0) };
            rt.CreateLinearGradientBrush(&span, None, &stops(&[(0.0, Color(a.1, 1.0)), (1.0, Color(b.1, 1.0))])?)
        };
        let all = D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h };
        let dot = |at, r| D2D1_ELLIPSE { point: at, radiusX: r, radiusY: r };
        rt.BeginDraw();
        rt.FillRectangle(&all, &fade((0.0, top), (h * 0.66, low))?);
        if sky == 0 {
            for _ in 0..170 {
                let b = rt.CreateSolidColorBrush(&Color(sun, dice.roll() * 0.85).d2d(), None)?;
                let at = v(dice.roll() * w, dice.roll() * h * 0.5);
                rt.FillEllipse(&dot(at, 0.4 + dice.roll() * 0.8), &b);
            }
        }
        let dusk = sky == 1;
        let (at, r) = (v(w * 0.7, h * if dusk { 0.4 } else { 0.2 }), h * if dusk { 0.085 } else { 0.045 });
        let halo = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: at,
            radiusX: h * 0.62,
            radiusY: h * 0.62,
            ..Default::default()
        };
        let glow = stops(&[(0.0, Color(sun, if dusk { 0.69 } else { 0.25 })), (1.0, Color(sun, 0.0))])?;
        rt.FillRectangle(&all, &rt.CreateRadialGradientBrush(&halo, None, &glow)?);
        rt.FillEllipse(&dot(at, r), &rt.CreateSolidColorBrush(&Color(sun, 1.0).d2d(), None)?);
        for (i, m) in hills.iter().enumerate() {
            let k = i as f32;
            let (base, tall) = (h * (0.46 + k * 0.12), h * (0.22 - k * 0.024));
            // Perfil por desplazamiento del punto medio.
            let mut p = vec![dice.roll(), dice.roll()];
            let mut amp = 1.0;
            for _ in 0..8 {
                let mut q = Vec::with_capacity(p.len() * 2);
                for j in p.windows(2) {
                    q.extend([j[0], (j[0] + j[1]) / 2.0 + (dice.roll() - 0.5) * amp]);
                }
                q.extend(p.last());
                p = q;
                amp *= 0.52;
            }
            let dx = w / (p.len() - 1) as f32;
            let y = |j: usize| base - (p[j] - 0.5) * tall * 1.7;
            let shape = d2d.CreatePathGeometry()?;
            let s = shape.Open()?;
            s.BeginFigure(v(0.0, h), D2D1_FIGURE_BEGIN_FILLED);
            (0..p.len()).for_each(|j| s.AddLine(v(j as f32 * dx, y(j))));
            s.AddLine(v(w, h));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            s.Close()?;
            let far = if i < 4 { hills[i.saturating_sub(1)] } else { *m };
            rt.FillGeometry(&shape, &fade((base - tall, *m), (base + tall * 1.5, far))?, None);
            if i < 3 {
                continue;
            }
            // Abetos en las dos lomas más cercanas.
            let color = if sky < 2 { *m } else { [0x5b7389, 0x34495c][i - 3] };
            let trees = d2d.CreatePathGeometry()?;
            let s = trees.Open()?;
            s.SetFillMode(D2D1_FILL_MODE_WINDING);
            for j in (0..p.len()).step_by(if i == 3 { 2 } else { 3 }) {
                if dice.roll() < 0.42 {
                    continue;
                }
                let x = j as f32 * dx + dice.roll() * 9.0;
                let foot = y(j) + 5.0;
                let t = h * if i == 3 { 0.045 } else { 0.12 } * (0.6 + dice.roll() * 0.7);
                for q in 0..4 {
                    let q = q as f32;
                    let (a, wide) = (foot - t + q * t * 0.23, t * (0.09 + q * 0.05));
                    s.BeginFigure(v(x, a), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLine(v(x + wide, a + t * 0.34));
                    s.AddLine(v(x - wide, a + t * 0.34));
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
            }
            s.Close()?;
            rt.FillGeometry(&trees, &rt.CreateSolidColorBrush(&Color(color, 1.0).d2d(), None)?, None);
        }
        rt.EndDraw(None, None)?;
        rt.GetBitmap()
    }
}
