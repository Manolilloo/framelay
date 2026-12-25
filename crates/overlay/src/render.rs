//! Dos formas de poner texto en pantalla sin entrar en el juego.
//!
//! - `layered`: Direct2D por software sobre una ventana por capas. No usa la GPU y es la que
//!   menos gasta con poco texto: es la principal.
//! - `gpu`: Direct2D sobre DirectComposition, sin copias. Es el respaldo, y la opción si algún día
//!   hay mucho que redibujar.

use crate::window::Window;
use framelay_osd::{Layout, paint};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            DirectComposition::*,
            Dxgi::{Common::*, *},
            Gdi::*,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{Interface, Result},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Gpu,
    Layered,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Gpu => "gpu",
            Self::Layered => "layered",
        }
    }
}

/// Limpia y dibuja: el destino es solo del overlay.
fn draw(rt: &ID2D1RenderTarget, l: &Layout) -> Result<()> {
    // SAFETY: recursos del mismo destino, y EndDraw siempre tras BeginDraw.
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F::default()));
        let r = paint(rt, l, (0.0, 0.0), None);
        rt.EndDraw(None, None).and(r)
    }
}

const PIXELS: D2D1_PIXEL_FORMAT =
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

/// Ventana más la forma de dibujar en ella. Se crean y se destruyen juntas.
pub enum Surface {
    Gpu(Gpu),
    Layered(Layered),
}

impl Surface {
    pub fn new(kind: Kind) -> Result<Self> {
        Ok(match kind {
            Kind::Gpu => Self::Gpu(Gpu::new()?),
            Kind::Layered => Self::Layered(Layered::new()?),
        })
    }

    pub fn window(&self) -> &Window {
        match self {
            Self::Gpu(g) => &g.window,
            Self::Layered(l) => &l.window,
        }
    }

    pub fn draw(&mut self, l: &Layout, at: (i32, i32)) -> Result<()> {
        match self {
            Self::Gpu(g) => g.draw(l, at),
            Self::Layered(s) => s.draw(l, at),
        }
    }
}

pub struct Gpu {
    ctx: ID2D1DeviceContext,
    swap: IDXGISwapChain1,
    size: (i32, i32),
    _tree: (IDCompositionDevice, IDCompositionTarget, IDCompositionVisual),
    // Al final: la ventana debe destruirse después de lo que dibuja en ella.
    window: Window,
}

impl Gpu {
    fn new() -> Result<Self> {
        let window = Window::new(WS_EX_NOREDIRECTIONBITMAP)?;
        let mut d3d = None;
        // SAFETY: objetos COM con contador; los punteros de salida son locales.
        unsafe {
            // Una ventana por capas no se ve hasta fijar su opacidad.
            SetLayeredWindowAttributes(window.0, COLORREF(0), 255, LWA_ALPHA)?;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let dxgi: IDXGIDevice = d3d.ok_or(E_FAIL)?.cast()?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let ctx = d2d.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 1,
                Height: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&dxgi, &desc, None)?;
            let comp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let target = comp.CreateTargetForHwnd(window.0, true)?;
            let visual = comp.CreateVisual()?;
            visual.SetContent(&swap)?;
            target.SetRoot(&visual)?;
            comp.Commit()?;
            Ok(Self { ctx, swap, size: (1, 1), _tree: (comp, target, visual), window })
        }
    }

    fn draw(&mut self, l: &Layout, at: (i32, i32)) -> Result<()> {
        // SAFETY: el destino se suelta antes de cambiar el tamaño, como exige DXGI.
        unsafe {
            if self.size != l.size {
                self.swap.ResizeBuffers(
                    0,
                    l.size.0 as u32,
                    l.size.1 as u32,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
                self.size = l.size;
            }
            let back: IDXGISurface = self.swap.GetBuffer(0)?;
            let p = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: PIXELS,
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bitmap = self.ctx.CreateBitmapFromDxgiSurface(&back, Some(&p))?;
            self.ctx.SetTarget(&bitmap);
            let r = draw(&self.ctx, l);
            self.ctx.SetTarget(None);
            r?;
            self.swap.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        self.window.place(at, l.size)
    }
}

pub struct Layered {
    rt: ID2D1DCRenderTarget,
    dc: HDC,
    bitmap: Option<(HBITMAP, (i32, i32))>,
    window: Window,
}

impl Layered {
    fn new() -> Result<Self> {
        let window = Window::new(WINDOW_EX_STYLE(0))?;
        let p = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: PIXELS,
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        // SAFETY: objetos propios; el contexto se libera en `drop`.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let rt = d2d.CreateDCRenderTarget(&p)?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(E_OUTOFMEMORY.into());
            }
            Ok(Self { rt, dc, bitmap: None, window })
        }
    }

    fn draw(&mut self, l: &Layout, at: (i32, i32)) -> Result<()> {
        let (w, h) = l.size;
        // SAFETY: mapa de bits propio, seleccionado en un contexto propio.
        unsafe {
            if self.bitmap.is_none_or(|b| b.1 != l.size) {
                let i = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                let new = CreateDIBSection(Some(self.dc), &i, DIB_RGB_COLORS, &mut bits, None, 0)?;
                SelectObject(self.dc, new.into());
                if let Some((old, _)) = self.bitmap.replace((new, l.size)) {
                    let _ = DeleteObject(old.into());
                }
            }
            self.rt.BindDC(self.dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
            draw(&self.rt, l)?;
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            UpdateLayeredWindow(
                self.window.0,
                None,
                Some(&POINT { x: at.0, y: at.1 }),
                Some(&SIZE { cx: w, cy: h }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}

impl Drop for Layered {
    fn drop(&mut self) {
        // SAFETY: primero el contexto, que tiene seleccionado el mapa de bits.
        unsafe {
            let _ = DeleteDC(self.dc);
            if let Some((b, _)) = self.bitmap {
                let _ = DeleteObject(b.into());
            }
        }
    }
}
