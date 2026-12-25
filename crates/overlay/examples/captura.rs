//! Copia un trozo de lo que sale por un monitor, con la duplicación de escritorio de Windows.
//! `captura X Y ANCHO ALTO [FOTOGRAMAS MILISEGUNDOS]` escribe píxeles BGRA en la salida: uno, o tantos con esa pausa.
//! El monitor se busca por esas coordenadas: nunca graba otro.

use std::{
    io::Write,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*},
        UI::HiDpi::*,
    },
    core::Interface,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<i32> = std::env::args().skip(1).map_while(|x| x.parse().ok()).collect();
    let [x, y, w, h, ref more @ ..] = a[..] else { return Err("faltan X Y ANCHO ALTO".into()) };
    let (mut left, pause) =
        if let [n, ms] = more { (*n, Duration::from_millis(*ms as u64)) } else { (1, Duration::ZERO) };
    let mut next = Instant::now();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let f: IDXGIFactory1 = CreateDXGIFactory1()?;
        for i in 0.. {
            let Ok(adapter) = f.EnumAdapters1(i) else { break };
            for o in 0.. {
                let Ok(out) = adapter.EnumOutputs(o) else { break };
                let r = out.GetDesc()?.DesktopCoordinates;
                if x < r.left || y < r.top || x + w > r.right || y + h > r.bottom {
                    continue;
                }
                let (mut d, mut c) = (None, None);
                let kind = D3D_DRIVER_TYPE_UNKNOWN;
                let flags = D3D11_CREATE_DEVICE_FLAG(0);
                D3D11CreateDevice(
                    &adapter,
                    kind,
                    HMODULE::default(),
                    flags,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d),
                    None,
                    Some(&mut c),
                )?;
                let (d, c): (ID3D11Device, ID3D11DeviceContext) = (d.unwrap(), c.unwrap());
                let dup = out.cast::<IDXGIOutput1>()?.DuplicateOutput(&d)?;
                // La primera imagen puede llegar vacía: vale la primera con contenido nuevo.
                let mut empty = 0;
                while empty < 50 {
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                    let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
                    if dup.AcquireNextFrame(200, &mut info, &mut res).is_err() {
                        empty += 1;
                        continue;
                    }
                    if info.LastPresentTime == 0 {
                        dup.ReleaseFrame()?;
                        empty += 1;
                        continue;
                    }
                    let t: ID3D11Texture2D = res.unwrap().cast()?;
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    t.GetDesc(&mut desc);
                    (desc.Width, desc.Height) = (w as u32, h as u32);
                    (desc.Usage, desc.BindFlags, desc.MiscFlags) = (D3D11_USAGE_STAGING, 0, 0);
                    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                    let mut s = None;
                    d.CreateTexture2D(&desc, None, Some(&mut s))?;
                    let s = s.unwrap();
                    let (l, t0) = ((x - r.left) as u32, (y - r.top) as u32);
                    let b =
                        D3D11_BOX { left: l, top: t0, front: 0, right: l + w as u32, bottom: t0 + h as u32, back: 1 };
                    c.CopySubresourceRegion(&s, 0, 0, 0, 0, &t, 0, Some(&b));
                    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                    c.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                    let mut stdout = std::io::stdout().lock();
                    for row in 0..h as usize {
                        let p = (m.pData as *const u8).add(row * m.RowPitch as usize);
                        stdout.write_all(std::slice::from_raw_parts(p, w as usize * 4))?;
                    }
                    c.Unmap(&s, 0);
                    dup.ReleaseFrame()?;
                    (left, empty) = (left - 1, 0);
                    if left <= 0 {
                        return Ok(());
                    }
                    next = (next + pause).max(Instant::now() - pause);
                }
                return Err("sin imagen".into());
            }
        }
    }
    Err("ese sitio no está dentro de un solo monitor".into())
}
