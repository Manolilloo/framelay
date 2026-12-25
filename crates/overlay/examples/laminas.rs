//! Dibuja cada diseño incluido en una imagen, sin ventanas ni motor, para poder mirarlos uno a uno.
//! Uso: laminas <carpeta> <escala> <caso>. Deja `<nombre>.raw` (BGRA) y escribe nombre, ancho, alto y margen.
//! Casos: normal, limite, sin, raro (cifras enormes), poco (cifras mínimas), tirones y opciones (cada pieza nueva
//! con sus ajustes cambiados).

use framelay_osd::{Advice, Design, Feed, Fonts, Keep, Kind, PRESETS, Piece, Row, layout, paint};
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashMap, time::Instant};
use windows::Win32::{
    Foundation::RECT,
    Graphics::{
        Direct2D::{Common::*, *},
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Gdi::*,
    },
};

/// Valor y unidad de una métrica en cada caso.
fn value(m: &str, case: &str) -> Option<(f64, &'static str)> {
    let gb = 1024f64.powi(3);
    let v = |a: f64, b: f64, c: f64, d: f64| match case {
        "limite" => b,
        "raro" => c,
        "poco" => d,
        _ => a,
    };
    if case == "sin" {
        return None;
    }
    Some(match m {
        "Performance.FPS" => (v(143.0, 57.0, 1240.0, 4.0), "frames_per_second"),
        "Performance.FPS.Low1" => (v(112.0, 24.0, 1003.0, 1.0), "frames_per_second"),
        _ if m.starts_with("Performance.FPS") => (v(96.0, 19.0, 899.0, 1.0), "frames_per_second"),
        _ if m.starts_with("Performance.") => (v(6.9, 17.4, 1250.5, 0.8), "millisecond"),
        "GPU.Memory.Used" => (v(9.6, 11.6, 23.4, 0.3) * gb, "byte"),
        "GPU.Memory.Total" => (v(12.0, 12.0, 24.0, 12.0) * gb, "byte"),
        "Memory.Used" => (v(17.1, 29.4, 126.0, 2.0) * gb, "byte"),
        _ if m.contains("Temperature") => (v(64.0, 83.0, 104.0, 7.0), "celsius"),
        _ if m.contains(".Power") => (v(214.0, 285.0, 1050.0, 3.0), "watt"),
        _ if m.contains(".Clock") => (v(2715.0, 2805.0, 5700.0, 210.0), "megahertz"),
        _ if m.contains("Fan") => (v(38.0, 71.0, 100.0, 0.0), "percent"),
        _ if m.starts_with("Storage") || m.starts_with("Network") => {
            (v(4.1, 88.0, 6900.0, 0.0) * 1048576.0, "byte_per_second")
        }
        "CPU.Usage.Total" => (v(37.0, 41.0, 100.0, 1.0), "percent"),
        _ => (v(71.0, 98.0, 100.0, 0.0), "percent"),
    })
}

fn rows(d: &Design, case: &str) -> Vec<Row> {
    let one = |m: String| {
        let s = match value(&m, case) {
            Some((v, u)) => {
                json!({ "metric": m, "category": "gpu", "device": "x", "unit": u, "status": "valid", "value": v })
            }
            None => {
                let unit = value(&m, "normal").map(|v| v.1);
                json!({ "metric": m, "category": "gpu", "device": "x", "unit": unit, "status": "sensor_unavailable" })
            }
        };
        Row::deserialize(json!({ "label": m, "request": m, "sensor": s })).expect("fila")
    };
    d.needs().into_iter().map(one).collect()
}

/// Nombre de un cambio y lo que hace.
type Change<'a> = (&'a str, &'a dyn Fn(&mut Design));

/// Las piezas nuevas como las dejaría alguien que toca todas sus opciones.
fn changed() -> Vec<(String, Design)> {
    let small = |d: &mut Design| d.width = 200.0;
    let boxed = |d: &mut Design| (d.stuck, d.fade, d.opacity, d.border) = (false, false, 85.0, true);
    let strip = |d: &mut Design| {
        (d.strip, d.fade, d.stuck, d.opacity, d.padding) = (true, false, false, 85.0, 14.0);
        d.pieces.insert(0, Piece::new(Kind::Big));
        d.pieces.push(Piece { below: true, ..Piece::new(Kind::Stats) });
    };
    let plain = |d: &mut Design| {
        for p in &mut d.pieces {
            (p.mate, p.trail, p.tint, p.head, p.line) = (false, false, false, false, false);
        }
    };
    let green = |d: &mut Design| {
        for p in &mut d.pieces {
            (p.color, p.plate, p.size) = (0x4fd6a0, 40.0, p.size * 1.4);
        }
    };
    let empty = |d: &mut Design| d.pieces.iter_mut().for_each(|p| p.more.clear());
    let half = |d: &mut Design| {
        let p = Piece { half: true, ..d.pieces[0].clone() };
        d.pieces = vec![p.clone(), p];
    };
    let all: [Change; 7] = [
        ("estrecho", &small),
        ("caja", &boxed),
        ("tira", &strip),
        ("soso", &plain),
        ("verde", &green),
        ("vacio", &empty),
        ("media", &half),
    ];
    let mut out = vec![];
    for id in ["pulse", "rings", "gauge", "levels", "tiles", "banner", "classic"] {
        for (name, f) in all {
            let mut d = Design::preset(id).expect("incluido");
            f(&mut d);
            out.push((format!("{id}-{name}"), d));
        }
    }
    out
}

fn main() -> windows::core::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [dir, k, case] = &a[..] else { panic!("uso: laminas <carpeta> <escala> <caso>") };
    let k: f32 = k.parse().expect("escala");
    let base = if case == "sin" { 0.0 } else { value("Performance.Frametime", case).map_or(7.0, |v| v.0 as f32) };
    let wave: Vec<f32> = (0..400u32)
        .map(|i| match i % 97 {
            n if case == "tirones" => base * [1.0, 1.0, 2.0, 1.0, 3.4, 1.0, 0.7, 8.0][(n * n % 13 % 8) as usize],
            40 => base * 2.6,
            41 => base * 1.4,
            n => base * (1.0 + ((n * 37 % 11) as f32 - 5.0) * 0.03),
        })
        .collect();
    let trails =
        if case == "sin" { HashMap::new() } else { HashMap::from([("Performance.Frametime".to_owned(), wave)]) };
    let mut fonts = Fonts::new()?;
    // SAFETY: objetos propios, sin ventanas; el mapa de bits vive hasta copiarlo.
    unsafe {
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let p = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = d2d.CreateDCRenderTarget(&p)?;
        let all = match case.as_str() {
            "opciones" => changed(),
            _ => PRESETS.iter().map(|p| (p.0.to_owned(), Design::preset(p.0).expect("incluido"))).collect(),
        };
        let only = std::env::var("LAMINAS_SOLO").ok();
        for (name, d) in all.into_iter().filter(|a| only.as_ref().is_none_or(|o| *o == a.0)) {
            let d = Design { size: 100.0, ..d };
            let rows = rows(&d, case);
            let advice = Advice::of(&rows);
            let feed = Feed { rows: &rows, trails: &trails, advice, notice: None, editing: false, charts: true };
            let mut keep = Keep::new();
            let l = layout(&mut fonts, &d, &feed, k, (3840, 2160), &mut keep)?;
            let (w, h) = l.size;
            let dc = CreateCompatibleDC(None);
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
            let map = CreateDIBSection(Some(dc), &i, DIB_RGB_COLORS, &mut bits, None, 0)?;
            SelectObject(dc, map.into());
            rt.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;
            let start = Instant::now();
            // Muchas veces seguidas se ve si la memoria crece.
            let times = std::env::var("LAMINAS_VECES").ok().and_then(|v| v.parse().ok()).unwrap_or(20u32);
            for _ in 0..times {
                let l = layout(&mut fonts, &d, &feed, k, (3840, 2160), &mut keep)?;
                rt.BeginDraw();
                rt.Clear(Some(&D2D1_COLOR_F::default()));
                paint(&rt, &l, (0.0, 0.0), None)?;
                rt.EndDraw(None, None)?;
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / times as f64;
            let data = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            std::fs::write(format!("{dir}/{name}.raw"), data).expect("escribir");
            println!("{name} {w} {h} {} {} {} {ms:.2}", d.at.0, d.at.1, d.stuck);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(map.into());
        }
    }
    Ok(())
}
