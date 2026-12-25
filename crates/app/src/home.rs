//! Pantalla de inicio: el último minuto del juego y del equipo.

use crate::{app::App, canvas::*, config::short, data::*, link::Engine, ui::*};
use framelay_osd::{Row, parts, unit as units};
use serde_json::Value;

/// Los datos llegan cada medio segundo: con este margen la curva avanza sin tirones.
const DELAY: f64 = 0.6;
const EDGE_X: f32 = 44.0;

/// Una columna de componente: su serie principal, la unidad y los detalles.
struct Part {
    main: usize,
    name: String,
    details: Vec<(String, String)>,
}

fn number(v: f64, unit: units::Unit) -> (String, &'static str) {
    parts(&units::Value::Number(v), unit)
}

impl App {
    fn unit(i: usize) -> units::Unit {
        use units::Unit::*;
        match i {
            FPS | LOW1 | LOW01 => FramesPerSecond,
            MS => Millisecond,
            GPU | CPU | RAM => Percent,
            GPU_T | CPU_T => Celsius,
            GPU_W | CPU_W => Watt,
            GPU_F | CPU_F => Megahertz,
            VRAM | RAM_U | RAM_L => Byte,
            _ => BytePerSecond,
        }
    }

    /// Valor de una serie ahora, o en el instante que se está mirando. Sin dato: `None`.
    fn value(&self, i: usize) -> Option<f64> {
        match self.back {
            Some(b) => self.series[i].at(self.now() - DELAY - b).map(f64::from),
            None => row(&self.rows, HOME[i]).and_then(Row::number),
        }
    }

    fn figure(&self, i: usize) -> (String, &'static str) {
        self.value(i).map_or(("—".into(), ""), |v| number(v, Self::unit(i)))
    }

    fn detail(&self, name: &str, i: usize) -> (String, String) {
        let able = row(&self.rows, HOME[i]).and_then(|r| r.sensor.as_ref());
        let text = match self.value(i) {
            Some(v) => {
                let (n, u) = number(v, Self::unit(i));
                format!("{n} {u}")
            }
            // Que falte un sensor no es lo mismo que no haber leído todavía.
            None if i == CPU_T && self.setup("sensors") == "off" => "sin activar".into(),
            None if self.rows.is_empty() || able.is_some_and(|s| s.reading != units::Reading::NotSupported) => {
                "—".into()
            }
            None => "sin sensor".into(),
        };
        (name.into(), text)
    }

    fn device(&self, category: &str, id: Option<&str>) -> Option<&Value> {
        let mut all = self.devices.as_array().into_iter().flatten().filter(|d| d["category"] == category);
        match id {
            Some(id) => all.find(|d| d["id"] == id),
            None => all.next(),
        }
    }

    fn components(&self) -> [Part; 4] {
        let id = |i: usize| row(&self.rows, HOME[i])?.sensor.as_ref().map(|s| s.device.clone());
        let name = |category, i, other: &str| {
            let d = self.device(category, id(i).as_deref());
            d.and_then(|d| d["name"].as_str()).map_or(other.to_owned(), short)
        };
        let gb = |d: &Value| -> u64 {
            let modules = d["properties"].as_array().into_iter().flatten();
            let size = |p: &Value| p[1].as_str()?.split_once(" GiB a ")?.0.parse::<u64>().ok();
            modules.filter_map(size).sum()
        };
        let ram = match self.device("memory", None).map_or(0, gb) {
            0 => "Memoria".into(),
            n => format!("{n} GB de memoria"),
        };
        let mut net = vec![self.detail("Sube", NET_S)];
        for r in self.rows.iter().filter(|r| r.metric() == "Storage.Space.Free").take(2) {
            let Some(s) = &r.sensor else { continue };
            let d = self.device("storage", Some(&s.device));
            let units = d.and_then(|d| d["properties"].as_array()?.iter().find(|p| p[0] == "Unidades")?[1].as_str());
            let (text, dim) = r.text();
            let text = if dim { text } else { format!("{text} libres") };
            net.push((format!("Disco {}", units.unwrap_or_default()), text));
        }
        [
            Part {
                main: GPU,
                name: name("gpu", GPU, "Gráfica"),
                details: vec![
                    self.detail("Temperatura", GPU_T),
                    self.detail("Consumo", GPU_W),
                    self.detail("VRAM", VRAM),
                ],
            },
            Part {
                main: CPU,
                name: name("cpu", CPU, "Procesador"),
                details: vec![
                    self.detail("Temperatura", CPU_T),
                    self.detail("Consumo", CPU_W),
                    self.detail("Reloj", CPU_F),
                ],
            },
            Part { main: RAM, name: ram, details: vec![self.detail("En uso", RAM_U), self.detail("Libre", RAM_L)] },
            Part { main: NET, name: "Red".into(), details: net },
        ]
    }

    /// Serie que ocupa la gráfica grande: sin juego no hay FPS que enseñar.
    fn shown(&self) -> usize {
        if self.hero == FPS && !self.playing() && self.series[FPS].max() == 0.0 { GPU } else { self.hero }
    }

    fn curve(&self, i: usize, r: Rect, top: f32) -> Vec<(f32, f32)> {
        let end = self.now() - DELAY;
        let x = |t: f64| r.right() - ((end - t) / SPAN * r.w as f64) as f32;
        let y = |v: f32| r.bottom() - share(v, top) * r.h;
        self.series[i].between(end - SPAN, end).map(|(t, v)| (x(t), y(v))).collect()
    }

    /// Techo de una gráfica: los porcentajes siempre llegan a 100.
    fn ceiling(&self, i: usize) -> f32 {
        match i {
            GPU | CPU | RAM => 100.0,
            // Una red parada no debe parecer un pico.
            NET => (self.series[i].max() * 1.15).max(1024.0 * 1024.0),
            _ => (self.series[i].max() * 1.2).max(30.0),
        }
    }

    pub fn home(&mut self, ui: &mut Ui, r: Rect) {
        const STRIP: f32 = 64.0;
        const PARTS: f32 = 282.0;
        let hero = Rect::new(r.x, r.y, r.w, r.h - STRIP - PARTS);
        let i = self.shown();
        let parts = self.components();
        self.timeline = hero;
        self.hero_graph(ui, hero, i, &parts);
        self.strip(ui, Rect::new(r.x, hero.bottom(), r.w, STRIP));
        let y = hero.bottom() + STRIP;
        let w = r.w / 4.0;
        for (k, p) in parts.iter().enumerate() {
            self.component(ui, Rect::new(r.x + k as f32 * w, y, w, PARTS), p, k == 0, i == p.main);
        }
    }

    fn hero_graph(&mut self, ui: &mut Ui, r: Rect, i: usize, all: &[Part]) {
        let want = self.ceiling(i);
        self.top = if self.top <= 0.0 { want } else { self.top + (want - self.top) * 0.18 };
        ui.tap(r.inset(6.0), 12.0, Act::Timeline);
        // La cifra manda: ocupa lo que la ventana permita. La curva empieza donde acaban los textos.
        let size = (r.w * 0.17).min(r.h * 0.5).clamp(96.0, 248.0);
        let base = r.y + 14.0 + size * 0.73;
        let top = base + 70.0;
        let g = Rect::new(r.x, top, r.w, r.bottom() - 1.0 - top);
        let line = self.curve(i, g, self.top);
        ui.inside(r, |ui| ui.c.curve(g, &line, 2.5, 0.22, INK));
        if let Some(b) = self.back {
            let x = g.right() - (b / SPAN) as f32 * g.w;
            ui.c.fill(Rect::new(x - 0.5, r.y + 8.0, 1.0, r.h - 8.0), 0.0, Color(0xffffff, 0.45));
            if let Some(v) = self.series[i].at(self.now() - DELAY - b) {
                let y = g.bottom() - share(v, self.top) * g.h;
                ui.c.disc((x, y), 5.5, INK);
            }
        }
        let (n, unit) = self.figure(i);
        let missing = self.value(i).is_none();
        let (big, ink) = if missing { (size * 0.4, FAINT) } else { (size, INK) };
        let w = ui.text(r.x + EDGE_X - size * 0.05, base, &n, big, 500, ink);
        let title = match i {
            FPS => "FPS".to_owned(),
            _ => {
                if !unit.is_empty() {
                    ui.text(r.x + EDGE_X + w + size * 0.02, base, unit, size * 0.24, 500, SOFT);
                }
                all.iter().find(|p| p.main == i).map_or(String::new(), |p| p.name.clone())
            }
        };
        ui.text(r.x + EDGE_X, base + 36.0, &title, 19.0, 400, SOFT);
        let permit = match self.setup("fps") {
            "missing" if self.asking == Some(Need::Fps) => Some("Esperando el permiso de Windows…"),
            "missing" => Some("Falta un permiso para ver los FPS"),
            "relogin" => Some("Cierra sesión en Windows y vuelve a entrar para ver los FPS"),
            _ => None,
        };
        let permit = permit.filter(|_| self.back.is_none() && self.engine == Engine::On);
        let (when, color) = match self.back {
            _ if permit.is_some() => (permit.unwrap_or_default().into(), ACCENT),
            Some(b) if b >= 0.05 => (format!("Hace {b:.1} s").replace('.', ","), ACCENT),
            _ if self.engine != Engine::On => ("El motor está cerrado".into(), SOFT),
            _ if i != FPS && self.hero == FPS => ("Abre un juego para ver sus FPS".into(), SOFT),
            _ => ("En directo".into(), SOFT),
        };
        let w = ui.text(r.x + EDGE_X, base + 62.0, &when, 19.0, 400, color);
        if permit.is_some() && self.setup("fps") == "missing" && self.asking.is_none() {
            ui.button(r.x + EDGE_X + w + 18.0, base + 38.0, "Activar FPS", true, Act::Setup(Need::Fps));
        }
        if i == FPS {
            let right = r.right() - EDGE_X;
            for (k, (name, v)) in
                [self.detail("1 % low", LOW1), self.detail("0,1 % low", LOW01), self.detail("Frametime", MS)]
                    .iter()
                    .enumerate()
            {
                let y = r.y + 40.0 + k as f32 * 33.0;
                ui.right(right, y, v.trim_end_matches(" FPS"), 19.0, 500, INK);
                ui.right(right - 106.0, y, name, 16.0, 400, SOFT);
            }
        }
    }

    /// Una barra por fotograma y los tirones del último minuto.
    fn strip(&mut self, ui: &mut Ui, r: Rect) {
        ui.c.fill(r, 0.0, Color(0xffffff, 0.02));
        ui.c.fill(Rect::new(r.x, r.y, r.w, 1.0), 0.0, EDGE);
        ui.c.fill(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), 0.0, EDGE);
        let base = r.y + 38.0;
        if self.frames.is_empty() {
            let t = if self.playing() { "Midiendo fotogramas…" } else { "Aquí verás cada fotograma y los tirones" };
            ui.text(r.x + EDGE_X, base, t, 15.0, 400, FAINT);
            return;
        }
        let now = self.now();
        let n = self.frames.stutters_since(now - SPAN);
        let label = if n == 1 { "tirón en un minuto" } else { "tirones en un minuto" };
        let w = ui.right(r.right() - EDGE_X, base, label, 15.0, 400, SOFT);
        let color = if n > 0 { ACCENT } else { INK };
        let w = w + 7.0 + ui.right(r.right() - EDGE_X - w - 7.0, base, &n.to_string(), 15.0, 500, color);
        let area = Rect::new(r.x + EDGE_X, r.y + 10.0, r.w - 2.0 * EDGE_X - w - 28.0, 44.0);
        let (bar, step) = (5.0, 8.0);
        let count = (area.w / step) as usize;
        let at = now - self.back.unwrap_or(0.0);
        for (k, v) in self.frames.before(at, count).enumerate() {
            let h = (v / (self.frames.usual * 2.1).max(0.1)).clamp(0.06, 1.0) * area.h;
            let slow = v > self.frames.limit;
            let x = area.right() - bar - k as f32 * step;
            ui.c.fill(Rect::new(x, area.bottom() - h, bar, h), 1.5, if slow { ACCENT } else { Color(0x8c93a1, 1.0) });
        }
    }

    fn component(&mut self, ui: &mut Ui, r: Rect, p: &Part, first: bool, on: bool) {
        let t = ui.tap(r.inset(3.0), 12.0, Act::Hero(p.main));
        if t.hover {
            ui.c.fill(r, 0.0, Color(0xffffff, 0.025));
        }
        if on {
            ui.c.fill(Rect::new(r.x, r.y, r.w, 2.0), 0.0, INK);
        }
        let x = r.x + if first { EDGE_X } else { 28.0 };
        let right = r.right() - 28.0;
        if !first {
            ui.c.fill(Rect::new(r.x, r.y, 1.0, r.h), 0.0, EDGE);
        }
        let name = ui.c.cut(&p.name, 15.0, 400, right - x);
        ui.text(x, r.y + 38.0, &name, 15.0, 400, SOFT);
        let (n, u) = self.figure(p.main);
        let (big, ink) = if self.value(p.main).is_none() { (30.0, FAINT) } else { (52.0, INK) };
        let w = ui.text(x - 2.0, r.y + 90.0, &n, big, 500, ink);
        ui.text(x + w + 5.0, r.y + 90.0, u, 22.0, 400, SOFT);
        let g = Rect::new(x, r.y + 108.0, right - x, 44.0);
        let line = self.curve(p.main, g, self.ceiling(p.main));
        ui.inside(Rect::new(g.x, g.y - 2.0, g.w, g.h + 4.0), |ui| {
            ui.c.curve(g, &line, 1.8, 0.14, Color(0xdfe3ea, 1.0))
        });
        for (k, (name, v)) in p.details.iter().enumerate() {
            let y = r.y + 188.0 + k as f32 * 27.0;
            let w = ui.text(x, y, name, 15.0, 400, SOFT);
            let v = ui.c.cut(v, 15.0, 400, right - x - w - 10.0);
            let missing = ["—", "sin sensor", "sin activar"].contains(&v.as_str());
            ui.right(right, y, &v, 15.0, 400, if missing { FAINT } else { INK });
        }
    }

    /// Mira el instante que hay bajo el ratón.
    pub fn look_at(&mut self, x: Option<f32>) -> bool {
        let t = self.timeline;
        // Antes del primer dato no hay nada que mirar.
        let known = self.series[self.shown()].start().map_or(0.0, |s| self.now() - DELAY - s).clamp(0.0, SPAN);
        let back = x.map(|x| (((t.right() - x) / t.w.max(1.0)) as f64 * SPAN).clamp(0.0, known));
        std::mem::replace(&mut self.back, back) != back
    }
}
