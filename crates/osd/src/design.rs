//! Un diseño del overlay: el panel y sus piezas, tal como se guardan en una página. Sin nada de Windows.
//! Lo que llega de un archivo o de otra persona se revisa campo a campo: nada puede romper el dibujo.

use serde_json::{Map, Value, json};

/// Tamaño de letra de un diseño al 100 %, en píxeles. Las demás medidas van en la misma escala.
pub const EM: f32 = 14.0;
pub const WHITE: u32 = 0xf6f7f9;
pub const AMBER: u32 = 0xffc24b;
pub const ORANGE: u32 = 0xff6a45;
/// Más piezas no caben en ninguna pantalla.
const MOST: usize = 40;

/// Lo que se sabe de una métrica para enseñarla.
pub struct Metric {
    pub id: &'static str,
    /// Nombre completo, para elegirla.
    pub name: &'static str,
    /// Nombre junto al valor.
    pub short: &'static str,
    /// Máximo de su barra. Cero: no tiene una escala que valga en cualquier equipo.
    pub top: f32,
    /// Malo es que baje, no que suba.
    pub low: bool,
}

const fn m(id: &'static str, name: &'static str, short: &'static str, top: f32) -> Metric {
    Metric { id, name, short, top, low: false }
}

const fn low(id: &'static str, name: &'static str, short: &'static str) -> Metric {
    Metric { id, name, short, top: 0.0, low: true }
}

/// Métricas que se ofrecen, por componente. En el archivo se puede escribir cualquier otra.
pub const METRICS: [(&str, &[Metric]); 6] = [
    (
        "Juego",
        &[
            low("Performance.FPS", "FPS", "FPS"),
            low("Performance.FPS.Low1", "1 % low", "1 % low"),
            low("Performance.FPS.Low01", "0,1 % low", "0,1 % low"),
            low("Performance.FPS.Average", "FPS de media", "Media"),
            low("Performance.FPS.Displayed", "FPS mostrados", "Mostrados"),
            m("Performance.Frametime", "Frametime", "Frametime", 0.0),
            m("Performance.Frametime.Max", "Fotograma más largo", "Más largo", 0.0),
            m("Performance.CPUBusy", "CPU por fotograma", "CPU", 0.0),
            m("Performance.GPUBusy", "GPU por fotograma", "GPU", 0.0),
            m("Performance.DisplayLatency", "Latencia de pantalla", "Latencia", 0.0),
        ],
    ),
    (
        "Gráfica",
        &[
            m("GPU.Usage.Total", "Uso", "GPU", 100.0),
            m("GPU.Temperature.Core", "Temperatura", "GPU", 100.0),
            m("GPU.Temperature.HotSpot", "Punto caliente", "Hot spot", 110.0),
            m("GPU.Power", "Consumo", "GPU", 0.0),
            m("GPU.Clock.Core", "Reloj", "Reloj GPU", 0.0),
            m("GPU.Memory.Used", "VRAM", "VRAM", 0.0),
            m("GPU.Fan.0.Speed", "Ventilador", "Ventilador", 0.0),
        ],
    ),
    (
        "Procesador",
        &[
            m("CPU.Usage.Total", "Uso", "CPU", 100.0),
            m("CPU.Usage.Busiest", "Hilo más cargado", "Hilo máx.", 100.0),
            m("CPU.Temperature.Package", "Temperatura", "CPU", 100.0),
            m("CPU.Power.Package", "Consumo", "CPU", 0.0),
            m("CPU.Clock.Active", "Reloj", "Reloj CPU", 0.0),
        ],
    ),
    ("Memoria", &[m("Memory.Usage", "RAM en %", "RAM", 100.0), m("Memory.Used", "RAM en GB", "RAM", 0.0)]),
    (
        "Discos",
        &[
            m("Storage.Read", "Lectura", "Lectura", 0.0),
            m("Storage.Write", "Escritura", "Escritura", 0.0),
            m("Storage.Activity", "Actividad", "Disco", 100.0),
            m("Storage.Temperature", "Temperatura", "Disco", 100.0),
            m("Storage.Temperature@*", "Temperatura de todos", "Discos", 100.0),
        ],
    ),
    ("Red", &[m("Network.Download", "Bajada", "Bajada", 0.0), m("Network.Upload", "Subida", "Subida", 0.0)]),
];

pub fn metric(id: &str) -> Option<&'static Metric> {
    METRICS.iter().flat_map(|g| g.1).find(|m| m.id == id)
}

/// La métrica con el total, para lo que se mide «de tanto».
pub fn total(id: &str) -> Option<String> {
    (id.contains(".Memory.Used") || id.starts_with("Memory.Used")).then(|| id.replace(".Used", ".Total"))
}

/// Color con el que se reconoce cada componente en las piezas que enseñan varios.
pub fn tone(id: &str) -> u32 {
    match id.split('.').next().unwrap_or_default() {
        "GPU" if id.contains(".Memory.") => 0x86b4ff,
        "GPU" => 0x4fd6a0,
        "CPU" => AMBER,
        "Performance" => ORANGE,
        "Memory" => 0xc4a6ff,
        "Storage" => 0xff9ec4,
        _ => 0x7fdcea,
    }
}

/// La temperatura que acompaña a un uso.
pub fn mate(id: &str) -> Option<&'static str> {
    match id {
        "GPU.Usage.Total" => Some("GPU.Temperature.Core"),
        "CPU.Usage.Total" | "CPU.Usage.Busiest" => Some("CPU.Temperature.Package"),
        "Storage.Activity" => Some("Storage.Temperature"),
        _ => None,
    }
}

/// ¿Se sabe cuánto es «lleno»? Sin eso no hay aro ni columna que valga.
pub fn fills(id: &str) -> bool {
    total(id).is_some() || metric(id).is_some_and(|m| m.top > 0.0)
}

pub(crate) const FRAMES: &str = "Performance.Frametime";
const LOW1: &str = "Performance.FPS.Low1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Big,
    Chart,
    Stats,
    Row,
    Wide,
    Tip,
    Title,
    Sep,
    /// La línea de cada fotograma, que corre hasta la cifra.
    Pulse,
    /// Una cifra dentro de varios aros.
    Rings,
    /// Cuentarrevoluciones.
    Gauge,
    /// Columnas de ecualizador.
    Levels,
    /// Fichas sueltas.
    Tiles,
    /// Rótulo de retransmisión.
    Banner,
    /// Tabla con una línea por componente.
    Table,
}

impl Kind {
    pub const ALL: [(Self, &'static str); 15] = [
        (Self::Big, "big"),
        (Self::Chart, "chart"),
        (Self::Stats, "stats"),
        (Self::Row, "row"),
        (Self::Wide, "memory"),
        (Self::Tip, "advice"),
        (Self::Title, "title"),
        (Self::Sep, "separator"),
        (Self::Pulse, "pulse"),
        (Self::Rings, "rings"),
        (Self::Gauge, "gauge"),
        (Self::Levels, "levels"),
        (Self::Tiles, "tiles"),
        (Self::Banner, "banner"),
        (Self::Table, "table"),
    ];

    /// Cuántos datos admite además del suyo.
    pub fn room(self) -> usize {
        match self {
            Self::Big | Self::Row | Self::Rings => 3,
            Self::Pulse | Self::Gauge | Self::Banner => 4,
            Self::Stats | Self::Levels => 5,
            Self::Tiles => 6,
            Self::Table => 14,
            _ => 0,
        }
    }

    /// ¿Enseña una métrica propia?
    pub fn measures(self) -> bool {
        !matches!(self, Self::Stats | Self::Tip | Self::Title | Self::Sep | Self::Levels | Self::Table)
    }

    /// ¿Sus datos se dibujan como parte de un total?
    pub fn shares(self) -> bool {
        matches!(self, Self::Rings | Self::Levels)
    }

    /// ¿Puede poner la temperatura junto al uso?
    pub fn mates(self) -> bool {
        matches!(self, Self::Rings | Self::Tiles | Self::Banner)
    }

    /// ¿Lleva fichas con fondo propio?
    pub fn plates(self) -> bool {
        matches!(self, Self::Tiles | Self::Banner)
    }

    /// ¿Da un color a cada componente?
    pub fn tints(self) -> bool {
        matches!(self, Self::Rings | Self::Banner | Self::Table)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plot {
    Area,
    Line,
    Bars,
}

/// Una pieza. Cada clase usa solo algunas opciones; las demás conservan su valor de partida.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub kind: Kind,
    pub metric: String,
    pub more: Vec<String>,
    /// Vacío: el nombre corto de la métrica.
    pub label: String,
    /// Ocupa media línea.
    pub half: bool,
    /// En %.
    pub size: f32,
    pub color: u32,
    /// A partir de aquí, o por debajo en los FPS, se pone amarilla. La memoria, en GB.
    pub alert: Option<f32>,
    pub bar: bool,
    pub plot: Plot,
    pub height: f32,
    /// FPS de la línea de referencia; cero, ninguna. En un cuentarrevoluciones, los FPS del final.
    pub guide: f32,
    /// Nombre y valor encima de la gráfica, o la lista al lado de los aros.
    pub head: bool,
    /// El consejo solo aparece si algo va al límite.
    pub only: bool,
    pub text: String,
    pub logo: bool,
    /// La línea de un separador, o la marca del 1 % low en un cuentarrevoluciones.
    pub line: bool,
    /// La temperatura, junto al uso.
    pub mate: bool,
    /// Con el ritmo de fotogramas dentro.
    pub trail: bool,
    /// Un color por componente en vez de uno solo.
    pub tint: bool,
    /// Opacidad de sus fichas, en %.
    pub plate: f32,
    /// En una tira, debajo de las demás.
    pub below: bool,
}

impl Piece {
    pub fn new(kind: Kind) -> Self {
        let list = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect();
        let (metric, more) = match kind {
            Kind::Big => ("Performance.FPS", list(&["Performance.FPS.Low1", "Performance.Frametime"])),
            Kind::Chart => ("Performance.Frametime", vec![]),
            Kind::Stats => ("", list(&["Performance.FPS.Low1", "Performance.FPS.Low01", "Performance.Frametime.Max"])),
            Kind::Row => ("GPU.Usage.Total", list(&["GPU.Temperature.Core"])),
            Kind::Wide => ("GPU.Memory.Used", vec![]),
            Kind::Pulse => (
                "Performance.FPS",
                list(&["GPU.Usage.Total", "GPU.Temperature.Core", "CPU.Usage.Total", "CPU.Temperature.Package"]),
            ),
            Kind::Rings | Kind::Banner => {
                ("Performance.FPS", list(&["GPU.Usage.Total", "CPU.Usage.Total", "GPU.Memory.Used"]))
            }
            Kind::Gauge => ("Performance.FPS", list(&["GPU.Temperature.Core", "CPU.Temperature.Package"])),
            Kind::Levels => ("", list(&["GPU.Usage.Total", "CPU.Usage.Total", "GPU.Memory.Used", "Memory.Usage"])),
            Kind::Tiles => ("Performance.FPS", list(&["GPU.Usage.Total", "CPU.Usage.Total"])),
            Kind::Table => (
                "",
                list(&[
                    "Performance.FPS",
                    LOW1,
                    "GPU.Usage.Total",
                    "GPU.Temperature.Core",
                    "GPU.Power",
                    "CPU.Usage.Total",
                    "CPU.Temperature.Package",
                    "CPU.Power.Package",
                    "GPU.Memory.Used",
                ]),
            ),
            _ => ("", vec![]),
        };
        Self {
            kind,
            metric: metric.into(),
            more,
            label: String::new(),
            half: false,
            size: 100.0,
            color: if kind == Kind::Tiles { ORANGE } else { WHITE },
            alert: None,
            bar: true,
            plot: Plot::Area,
            height: match kind {
                Kind::Sep => 8.0,
                Kind::Pulse => 80.0,
                Kind::Levels => 144.0,
                _ => 54.0,
            },
            guide: if kind == Kind::Gauge { 165.0 } else { 0.0 },
            head: true,
            only: false,
            text: if kind == Kind::Title { "Framelay".into() } else { String::new() },
            logo: true,
            line: true,
            mate: true,
            trail: true,
            tint: true,
            plate: 92.0,
            below: false,
        }
    }

    /// Nombre y valor, sin barra.
    pub fn plain(metric: &str) -> Self {
        Self { metric: metric.into(), more: vec![], bar: false, ..Self::new(Kind::Row) }
    }

    fn with(kind: Kind, metric: &str, more: &[&str]) -> Self {
        Self { metric: metric.into(), more: more.iter().map(|s| (*s).to_owned()).collect(), ..Self::new(kind) }
    }

    fn read(v: &Value) -> Option<Self> {
        let kind = Kind::ALL.iter().find(|k| v["kind"] == k.1)?.0;
        let p = Self::new(kind);
        let list = v["more"].as_array().map(|l| {
            let all = l.iter().filter_map(Value::as_str).filter(|s| !s.is_empty() && s.len() < 80);
            all.take(kind.room()).map(str::to_owned).collect()
        });
        let named = |s: &str| v[s].as_str().filter(|s| !s.is_empty() && s.len() < 80).map(str::to_owned);
        Some(Self {
            kind,
            metric: named("metric").filter(|_| kind.measures()).unwrap_or(p.metric),
            more: list.unwrap_or(p.more),
            label: text(&v["label"], ""),
            half: flag(&v["half"], false),
            size: number(&v["size"], 60.0, 220.0, p.size),
            color: color(&v["color"], p.color),
            alert: v["alert"].as_f64().map(|n| n.clamp(0.0, 99_999.0) as f32),
            bar: flag(&v["bar"], p.bar),
            plot: match v["plot"].as_str() {
                Some("line") => Plot::Line,
                Some("bars") => Plot::Bars,
                _ => Plot::Area,
            },
            height: number(&v["height"], if kind == Kind::Sep { 1.0 } else { 16.0 }, 160.0, p.height),
            guide: number(&v["guide"], if kind == Kind::Gauge { 30.0 } else { 0.0 }, 480.0, p.guide),
            head: flag(&v["head"], p.head),
            only: flag(&v["only"], p.only),
            text: text(&v["text"], &p.text),
            logo: flag(&v["logo"], p.logo),
            line: flag(&v["line"], p.line),
            mate: flag(&v["mate"], p.mate),
            trail: flag(&v["trail"], p.trail),
            tint: flag(&v["tint"], p.tint),
            plate: number(&v["plate"], 0.0, 100.0, p.plate),
            below: flag(&v["below"], p.below),
        })
    }

    /// Solo lo que cambia respecto a una recién puesta.
    fn write(&self) -> Value {
        let p = Self::new(self.kind);
        let name = Kind::ALL.iter().find(|k| k.0 == self.kind).map_or("", |k| k.1);
        let mut o = Map::from_iter([("kind".to_owned(), json!(name))]);
        let mut put = |k: &str, changed: bool, v: Value| {
            if changed {
                o.insert(k.into(), v);
            }
        };
        put("metric", self.metric != p.metric, json!(self.metric));
        put("more", self.more != p.more, json!(self.more));
        put("label", self.label != p.label, json!(self.label));
        put("half", self.half != p.half, json!(self.half));
        put("size", self.size != p.size, tidy(self.size));
        put("color", self.color != p.color, hex(self.color));
        put("alert", self.alert.is_some(), tidy(self.alert.unwrap_or_default()));
        put("bar", self.bar != p.bar, json!(self.bar));
        let plot = match self.plot {
            Plot::Area => "area",
            Plot::Line => "line",
            Plot::Bars => "bars",
        };
        put("plot", self.plot != p.plot, json!(plot));
        put("height", self.height != p.height, tidy(self.height));
        put("guide", self.guide != p.guide, tidy(self.guide));
        put("head", self.head != p.head, json!(self.head));
        put("only", self.only != p.only, json!(self.only));
        put("text", self.text != p.text, json!(self.text));
        put("logo", self.logo != p.logo, json!(self.logo));
        put("line", self.line != p.line, json!(self.line));
        put("mate", self.mate != p.mate, json!(self.mate));
        put("trail", self.trail != p.trail, json!(self.trail));
        put("tint", self.tint != p.tint, json!(self.tint));
        put("plate", self.plate != p.plate, tidy(self.plate));
        put("below", self.below != p.below, json!(self.below));
        Value::Object(o)
    }

    /// Métrica de la que dibuja una gráfica.
    pub fn charts(&self) -> Option<&str> {
        match self.kind {
            Kind::Chart => Some(&self.metric),
            Kind::Pulse => Some(FRAMES),
            Kind::Tiles | Kind::Banner if self.trail => Some(FRAMES),
            _ => None,
        }
    }

    /// La que marca un cuentarrevoluciones, si es de FPS.
    pub(crate) fn marks(&self) -> Option<&'static str> {
        let on = self.kind == Kind::Gauge && self.line && self.metric == "Performance.FPS";
        on.then_some(LOW1)
    }

    /// ¿Hay que avisar con este valor?
    pub fn alarmed(&self, v: Option<f64>) -> bool {
        let (Some(limit), Some(v)) = (self.alert, v) else { return false };
        let v = if total(&self.metric).is_some() { v / 1024f64.powi(3) } else { v };
        if metric(&self.metric).is_some_and(|m| m.low) { v < limit as f64 } else { v >= limit as f64 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Design {
    /// Una tira: las piezas van una al lado de otra.
    pub strip: bool,
    /// Medidas en píxeles, al 100 %.
    pub width: f32,
    pub gap: f32,
    pub padding: f32,
    pub radius: f32,
    /// Sitio, de 0 a 1 del hueco que queda libre: vale para cualquier pantalla.
    pub at: (f32, f32),
    /// En %.
    pub size: f32,
    pub opacity: f32,
    pub background: u32,
    pub border: bool,
    pub shadow: bool,
    /// Pegado al borde de la pantalla que toque, sin margen.
    pub stuck: bool,
    /// El fondo se desvanece hacia fuera, sin caja.
    pub fade: bool,
    pub pieces: Vec<Piece>,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            strip: false,
            width: 288.0,
            gap: 11.0,
            padding: 18.0,
            radius: 18.0,
            at: (0.0, 0.0),
            size: 115.0,
            opacity: 85.0,
            background: 0x08090b,
            border: false,
            shadow: false,
            stuck: false,
            fade: false,
            pieces: vec![],
        }
    }
}

/// Diseños que vienen con el programa: nombre en el archivo y nombre a la vista.
pub const PRESETS: [(&str, &str); 12] = [
    ("compact", "Compacto"),
    ("complete", "Completo"),
    ("strip", "Tira"),
    ("fps", "Solo FPS"),
    ("pulse", "Pulso"),
    ("island", "Isla"),
    ("rings", "Aros"),
    ("banner", "Directo"),
    ("tiles", "Mosaico"),
    ("gauge", "Arco"),
    ("levels", "Niveles"),
    ("classic", "Clásico"),
];

/// Lo que hace falta para el consejo.
pub(crate) const ADVICE: [&str; 5] =
    ["Performance.FPS", "GPU.Usage.Total", "CPU.Usage.Busiest", "GPU.Memory.Used", "GPU.Memory.Total"];

impl Design {
    /// Panel vacío con el sitio (`top-left`, `bottom`…), el tamaño de letra y la opacidad de la
    /// configuración general.
    pub fn base(position: &str, font: f32, opacity: f32) -> Self {
        let on = |first: &str, last: &str| {
            if position.contains(first) {
                0.0
            } else if position.contains(last) {
                1.0
            } else {
                0.5
            }
        };
        let size = (font / EM * 20.0).round() * 5.0;
        Self {
            at: (on("left", "right"), on("top", "bottom")),
            size: size.clamp(50.0, 400.0),
            opacity: (opacity * 100.0).round().clamp(0.0, 100.0),
            ..Self::default()
        }
    }

    pub fn preset(name: &str) -> Option<Self> {
        let row = |m: &str, more: &[&str]| Piece::with(Kind::Row, m, more);
        let warn = |p: Piece, n: f32| Piece { alert: Some(n), ..p };
        let small = |m: &str, label: &str| Piece { half: true, label: label.into(), ..Piece::plain(m) };
        let plain = |m: &str, more: &[&str]| Piece { bar: false, ..row(m, more) };
        let (low1, low01, ft) = ("Performance.FPS.Low1", "Performance.FPS.Low01", "Performance.Frametime");
        let bars = Piece { plot: Plot::Bars, head: false, height: 30.0, ..Piece::new(Kind::Chart) };
        Some(match name {
            "compact" => Self {
                width: 304.0,
                pieces: vec![
                    Piece::new(Kind::Big),
                    bars,
                    row("GPU.Usage.Total", &["GPU.Temperature.Core", "GPU.Power"]),
                    row("CPU.Usage.Total", &["CPU.Power.Package"]),
                    row("Memory.Usage", &[]),
                ],
                ..Self::default()
            },
            "complete" => Self {
                width: 312.0,
                gap: 12.0,
                pieces: vec![
                    Piece { size: 95.0, ..Piece::new(Kind::Title) },
                    Piece {
                        size: 110.0,
                        ..Piece::with(Kind::Big, "Performance.FPS", &["Performance.FPS.Average", ft])
                    },
                    Piece { color: ORANGE, guide: 60.0, ..Piece::new(Kind::Chart) },
                    Piece::with(Kind::Stats, "", &[low1, low01, "Performance.Frametime.Max"]),
                    Piece::new(Kind::Sep),
                    Piece::new(Kind::Tip),
                    Piece::new(Kind::Sep),
                    warn(row("GPU.Usage.Total", &["GPU.Temperature.Core", "GPU.Power"]), 95.0),
                    warn(row("CPU.Usage.Total", &["CPU.Power.Package"]), 95.0),
                    warn(row("CPU.Usage.Busiest", &[]), 95.0),
                    row("Memory.Usage", &["Memory.Used"]),
                    Piece::new(Kind::Wide),
                    small("GPU.Clock.Core", "Reloj GPU"),
                    small("GPU.Fan.0.Speed", "Vent."),
                    small("Storage.Read", "Disco"),
                    small("Network.Download", "Red"),
                ],
                ..Self::default()
            },
            "strip" => Self {
                strip: true,
                at: (0.5, 0.0),
                padding: 12.0,
                gap: 10.0,
                radius: 14.0,
                pieces: vec![
                    Piece::with(Kind::Big, "Performance.FPS", &[low1]),
                    Piece { height: 22.0, ..bars },
                    Piece::new(Kind::Sep),
                    plain("GPU.Usage.Total", &["GPU.Temperature.Core"]),
                    plain("CPU.Usage.Total", &[]),
                    plain("GPU.Memory.Used", &[]),
                ],
                ..Self::default()
            },
            "fps" => Self {
                width: 180.0,
                at: (1.0, 0.0),
                padding: 14.0,
                opacity: 0.0,
                shadow: true,
                pieces: vec![Piece {
                    color: 0x5fd39a,
                    alert: Some(60.0),
                    ..Piece::with(Kind::Big, "Performance.FPS", &[])
                }],
                ..Self::default()
            },
            "pulse" => Self {
                width: 560.0,
                at: (1.0, 0.04),
                padding: 26.0,
                opacity: 80.0,
                background: 0x06090f,
                stuck: true,
                fade: true,
                pieces: vec![Piece::new(Kind::Pulse)],
                ..Self::default()
            },
            "island" => Self {
                strip: true,
                at: (0.5, 0.0),
                padding: 13.0,
                gap: 11.0,
                radius: 24.0,
                opacity: 100.0,
                background: 0,
                stuck: true,
                pieces: vec![
                    Piece::with(Kind::Big, "Performance.FPS", &[]),
                    Piece { height: 22.0, ..bars },
                    plain("GPU.Temperature.Core", &[]),
                    plain("CPU.Temperature.Package", &[]),
                    Piece { only: true, below: true, color: AMBER, ..Piece::new(Kind::Tip) },
                ],
                ..Self::default()
            },
            "rings" => Self {
                width: 360.0,
                padding: 14.0,
                radius: 30.0,
                opacity: 88.0,
                background: 0x090c12,
                pieces: vec![Piece::new(Kind::Rings)],
                ..Self::default()
            },
            "banner" => Self {
                strip: true,
                at: (0.5, 1.0),
                padding: 0.0,
                radius: 0.0,
                opacity: 0.0,
                background: 0x0b0e14,
                pieces: vec![Piece::new(Kind::Banner)],
                ..Self::default()
            },
            "tiles" => Self {
                width: 354.0,
                padding: 0.0,
                radius: 0.0,
                opacity: 0.0,
                background: 0x0b0f17,
                pieces: vec![Piece::new(Kind::Tiles)],
                ..Self::default()
            },
            "gauge" => Self {
                width: 334.0,
                at: (1.0, 1.0),
                padding: 40.0,
                opacity: 82.0,
                background: 0x05080e,
                fade: true,
                pieces: vec![Piece::new(Kind::Gauge)],
                ..Self::default()
            },
            "levels" => Self {
                width: 244.0,
                at: (1.0, 0.5),
                gap: 14.0,
                radius: 22.0,
                opacity: 90.0,
                background: 0x090c12,
                pieces: vec![Piece::with(Kind::Big, "Performance.FPS", &[low1]), Piece::new(Kind::Levels)],
                ..Self::default()
            },
            "classic" => Self {
                width: 290.0,
                padding: 6.0,
                gap: 6.0,
                opacity: 0.0,
                shadow: true,
                pieces: vec![
                    Piece::new(Kind::Table),
                    Piece { plot: Plot::Line, head: false, height: 40.0, ..Piece::new(Kind::Chart) },
                ],
                ..Self::default()
            },
            _ => return None,
        })
    }

    /// Diseño escrito en una página: el nombre de uno de los incluidos o sus piezas. `base` trae lo
    /// que no diga del panel: sitio, tamaño y fondo.
    pub fn read(v: &Value, base: &Self) -> Option<Self> {
        let d = Self::default();
        if let Some(name) = v.as_str() {
            let p = Self::preset(name)?;
            // Los incluidos sin sitio propio van donde diga la configuración.
            let at = if p.at == (0.0, 0.0) { base.at } else { p.at };
            // Una opacidad elegida a propósito es parte del diseño.
            let own = p.opacity != d.opacity;
            return Some(Self { at, size: base.size, opacity: if own { p.opacity } else { base.opacity }, ..p });
        }
        let all = v["pieces"].as_array()?;
        Some(Self {
            strip: v["direction"] == "row",
            width: number(&v["width"], 120.0, 560.0, d.width),
            gap: number(&v["gap"], 0.0, 30.0, d.gap),
            padding: number(&v["padding"], 0.0, 40.0, d.padding),
            radius: number(&v["radius"], 0.0, 40.0, d.radius),
            at: (number(&v["x"], 0.0, 1.0, base.at.0), number(&v["y"], 0.0, 1.0, base.at.1)),
            size: number(&v["size"], 50.0, 400.0, base.size),
            opacity: number(&v["opacity"], 0.0, 100.0, base.opacity),
            background: color(&v["background"], d.background),
            border: flag(&v["border"], false),
            shadow: flag(&v["shadow"], false),
            stuck: flag(&v["stuck"], false),
            fade: flag(&v["fade"], false),
            pieces: all.iter().filter_map(Piece::read).take(MOST).collect(),
        })
    }

    pub fn write(&self) -> Value {
        let d = Self::default();
        let mut o = Map::new();
        let mut put = |k: &str, changed: bool, v: Value| {
            if changed {
                o.insert(k.into(), v);
            }
        };
        put("direction", self.strip, json!("row"));
        put("width", self.width != d.width, tidy(self.width));
        put("gap", self.gap != d.gap, tidy(self.gap));
        put("padding", self.padding != d.padding, tidy(self.padding));
        put("radius", self.radius != d.radius, tidy(self.radius));
        // Siempre: si faltaran, se tomarían de la configuración general.
        put("x", true, tidy(self.at.0));
        put("y", true, tidy(self.at.1));
        put("size", true, tidy(self.size));
        put("opacity", true, tidy(self.opacity));
        put("background", self.background != d.background, hex(self.background));
        put("border", self.border, json!(true));
        put("shadow", self.shadow, json!(true));
        put("stuck", self.stuck, json!(true));
        put("fade", self.fade, json!(true));
        put("pieces", true, self.pieces.iter().map(Piece::write).collect());
        Value::Object(o)
    }

    /// Para una página que solo dice qué métricas quiere. `style`: `line` o `fps`; otro, una columna.
    pub fn from_metrics(metrics: &[String], graphs: &[String], style: &str, base: &Self) -> Self {
        let fps = "Performance.FPS";
        let has = |m: &str| metrics.iter().any(|x| x == m);
        let strip = style == "line";
        let start = Self { shadow: base.opacity < 60.0, ..base.clone() };
        if style == "fps" {
            return Self { width: 180.0, padding: 14.0, pieces: vec![Piece::with(Kind::Big, fps, &[])], ..start };
        }
        let mut pieces: Vec<Piece> = vec![];
        for x in metrics {
            // Lo del juego acompaña a la cifra grande; lo de un componente, a su barra.
            let same = |p: &Piece| match p.kind {
                Kind::Big => x.starts_with("Performance."),
                _ => p.bar && p.metric.split('.').next() == x.split('.').next(),
            };
            let known = metric(x);
            if let Some(p) = pieces.iter_mut().find(|p| known.is_some() && p.more.len() < p.kind.room() && same(p)) {
                p.more.push(x.clone());
            } else if x == fps {
                pieces.insert(0, Piece::with(Kind::Big, x, &[]));
            } else {
                let bar = matches!(x.as_str(), "GPU.Usage.Total" | "CPU.Usage.Total" | "Memory.Usage");
                pieces.push(Piece { bar, ..Piece::plain(x) });
            }
        }
        if strip {
            pieces.iter_mut().for_each(|p| p.bar = false);
        }
        for g in graphs {
            let ft = g == "Performance.Frametime";
            let p = Piece {
                metric: g.clone(),
                plot: if ft { Plot::Bars } else { Plot::Area },
                head: !ft,
                height: if strip { 22.0 } else { 30.0 },
                ..Piece::new(Kind::Chart)
            };
            let at = usize::from(ft && has(fps)).min(pieces.len());
            pieces.insert(if ft { at } else { pieces.len() }, p);
        }
        let shape = if strip { (12.0, 10.0, 14.0) } else { (18.0, 11.0, 18.0) };
        Self { strip, width: 304.0, padding: shape.0, gap: shape.1, radius: shape.2, pieces, ..start }
    }

    /// Métricas que hay que medir para enseñarlo, sin repetir. Nunca vacío: una página exige alguna.
    pub fn needs(&self) -> Vec<String> {
        let mut all: Vec<String> = vec![];
        for p in &self.pieces {
            if p.kind.measures() {
                all.push(p.metric.clone());
                all.extend(total(&p.metric).filter(|_| matches!(p.kind, Kind::Row | Kind::Wide | Kind::Gauge)));
            }
            all.extend(p.more.iter().cloned());
            if p.kind.shares() || p.kind == Kind::Banner {
                all.extend(p.more.iter().filter_map(|m| total(m)));
            }
            if p.kind.mates() && p.mate {
                all.extend(p.more.iter().filter_map(|m| mate(m)).map(str::to_owned));
            }
            all.extend(p.charts().or(p.marks()).map(str::to_owned));
            if p.kind == Kind::Tip {
                all.extend(ADVICE.map(str::to_owned));
            }
        }
        let mut seen = std::collections::HashSet::new();
        all.retain(|m| !m.is_empty() && seen.insert(m.clone()));
        if all.is_empty() {
            all.push("Performance.FPS".into());
        }
        all
    }

    /// Métricas de sus gráficas.
    pub fn charts(&self) -> impl Iterator<Item = &str> {
        self.pieces.iter().filter_map(Piece::charts)
    }

    /// Bordes de la pantalla a los que va pegado: izquierda, arriba, derecha y abajo.
    pub fn edges(&self) -> [bool; 4] {
        [self.at.0 <= 0.0, self.at.1 <= 0.0, self.at.0 >= 1.0, self.at.1 >= 1.0].map(|e| e && self.stuck)
    }

    /// Texto para enviárselo a otra persona.
    pub fn code(&self, name: &str) -> String {
        let mut v = self.write();
        v["name"] = json!(name);
        format!("FL1.{}", encode(v.to_string().as_bytes()))
    }

    /// Lo contrario. Solo admite métricas conocidas: las demás podrían no poder guardarse.
    pub fn from_code(code: &str) -> Option<(String, Self)> {
        let packed: String = code.trim().strip_prefix("FL1.")?.split_whitespace().collect();
        if packed.len() > 60_000 {
            return None;
        }
        let v: Value = serde_json::from_slice(&decode(&packed)?).ok()?;
        let mut d = Self::read(&v, &Self::default()).filter(|_| v.is_object())?;
        for p in &mut d.pieces {
            let known = metric(&p.metric).is_some_and(|m| match p.kind {
                Kind::Wide => total(m.id).is_some(),
                Kind::Gauge => m.low || fills(m.id),
                _ => true,
            });
            if !known {
                p.metric = Piece::new(p.kind).metric;
            }
            let shares = p.kind.shares();
            p.more.retain(|m| metric(m).is_some() && (!shares || fills(m)));
        }
        let name = text(&v["name"], "Traído").trim().chars().take(24).collect::<String>();
        Some((if name.is_empty() { "Traído".into() } else { name }, d))
    }
}

fn number(v: &Value, min: f32, max: f32, default: f32) -> f32 {
    v.as_f64().map_or(default, |n| (n as f32).clamp(min, max))
}

fn flag(v: &Value, default: bool) -> bool {
    v.as_bool().unwrap_or(default)
}

/// Un texto corto, sin saltos de línea ni otros caracteres de control.
fn text(v: &Value, default: &str) -> String {
    v.as_str().unwrap_or(default).chars().filter(|c| !c.is_control()).take(40).collect()
}

fn color(v: &Value, default: u32) -> u32 {
    let hex = v.as_str().and_then(|s| s.strip_prefix('#')).filter(|s| s.len() == 6);
    hex.and_then(|s| u32::from_str_radix(s, 16).ok()).unwrap_or(default)
}

fn hex(c: u32) -> Value {
    json!(format!("#{c:06x}"))
}

/// 0.35 y no 0.3499999940395355; 300 y no 300.0.
fn tidy(v: f32) -> Value {
    let v = (v as f64 * 1000.0).round() / 1000.0;
    if v.fract() == 0.0 { json!(v as i64) } else { json!(v) }
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | c.get(i).copied().unwrap_or(0) as u32);
        for i in 0..4 {
            s.push(if i > c.len() { '=' } else { DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char });
        }
    }
    s
}

fn decode(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut n, mut bits) = (vec![], 0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        n = n << 6 | DIGITS.iter().position(|d| *d == c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
            n &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_design_survives_being_saved_and_shared() {
        for (name, _) in PRESETS {
            let d = Design::preset(name).unwrap();
            assert_eq!(Design::read(&d.write(), &Design::default()), Some(d.clone()), "{name}");
            let (n, back) = Design::from_code(&d.code("Mi diseño ñ")).unwrap();
            assert_eq!((n.as_str(), back), ("Mi diseño ñ", d.clone()));
            assert!(d.needs().iter().all(|m| metric(m).is_some() || m.ends_with(".Total")), "{:?}", d.needs());
        }
        let mut d = Design { at: (0.35, 1.0), background: 0x102030, border: true, ..Design::default() };
        let more = vec!["GPU.Power".to_owned()];
        d.pieces
            .push(Piece { label: "Mía".into(), half: true, alert: Some(0.5), more, ..Piece::plain("GPU.Voltage") });
        assert_eq!(Design::read(&d.write(), &Design::default()), Some(d));
    }

    #[test]
    fn whatever_arrives_is_checked() {
        let base = Design::default();
        let v = json!({ "width": 1e12, "x": -4, "y": "abajo", "size": null, "background": "rojo", "pieces": [
            3, null, { "kind": "nada" }, { "kind": "big", "size": 9999, "metric": 7, "more": ["a", 2, "", "b", "c", "d", "e"] },
            { "kind": "title", "text": "a\nb\u{0}".repeat(90), "color": "#12345" },
        ] });
        let d = Design::read(&v, &base).unwrap();
        assert_eq!((d.width, d.at, d.size, d.background), (560.0, (0.0, 0.0), 115.0, 0x08090b));
        assert_eq!((d.pieces.len(), d.pieces[0].size, d.pieces[0].metric.as_str()), (2, 220.0, "Performance.FPS"));
        assert_eq!(d.pieces[0].more, ["a", "b", "c"]);
        assert_eq!((d.pieces[1].text.len(), d.pieces[1].color), (40, WHITE));
        let many = json!({ "pieces": vec![json!({ "kind": "big" }); 500] });
        assert_eq!(Design::read(&many, &base).unwrap().pieces.len(), MOST);
        for bad in ["", "FL1.", "FL1.@@", "FL1.e30=", "hola", "FL2.e30="] {
            assert!(Design::from_code(bad).is_none(), "{bad}");
        }
        assert!(Design::read(&json!("otro"), &base).is_none() && Design::read(&Value::Null, &base).is_none());
        let odd = json!({ "pieces": [{ "kind": "row", "metric": "Una cosa", "more": ["__proto__", "GPU.Power"] },
            { "kind": "memory", "metric": "GPU.Power" }] });
        let (_, d) = Design::from_code(&format!("FL1.{}", encode(odd.to_string().as_bytes()))).unwrap();
        assert_eq!(
            (d.pieces[0].metric.as_str(), &d.pieces[0].more[..]),
            ("GPU.Usage.Total", &["GPU.Power".into()][..])
        );
        assert_eq!(d.pieces[1].metric, "GPU.Memory.Used");
    }

    #[test]
    fn base64_like_everyone_else() {
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!((encode(a.as_bytes()).as_str(), decode(b).unwrap()), (b, a.as_bytes().to_vec()));
        }
    }

    #[test]
    fn a_page_without_design_gets_one_from_its_metrics() {
        let list = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let m = list(&[
            "GPU.Usage.Total",
            "Performance.FPS",
            "Performance.FPS.Low1",
            "GPU.Power",
            "GPU.Rara",
            "Memory.Used",
        ]);
        let d = Design::from_metrics(&m, &list(&["Performance.Frametime"]), "panel", &Design::default());
        let got: Vec<_> = d.pieces.iter().map(|p| (p.kind, p.metric.as_str(), p.more.len(), p.bar)).collect();
        let want = [
            (Kind::Big, "Performance.FPS", 1, true),
            (Kind::Chart, "Performance.Frametime", 0, true),
            (Kind::Row, "GPU.Usage.Total", 1, true),
            (Kind::Row, "GPU.Rara", 0, false),
            (Kind::Row, "Memory.Used", 0, false),
        ];
        assert_eq!(got, want);
        let line = Design::from_metrics(&m, &[], "line", &Design::default());
        assert!(line.strip && line.pieces.iter().all(|p| p.kind != Kind::Row || !p.bar));
        assert_eq!(Design::from_metrics(&m, &[], "fps", &Design::default()).pieces.len(), 1);
    }

    #[test]
    fn the_general_settings_are_the_starting_point() {
        let b = Design::base("bottom-right", 16.0, 0.85);
        assert_eq!((b.at, b.size, b.opacity), ((1.0, 1.0), 115.0, 85.0));
        assert_eq!((Design::base("top", 1.0, 2.0).at, Design::base("left", 900.0, 0.0).size), ((0.5, 0.0), 400.0));
        let d = Design::read(&json!("compact"), &b).unwrap();
        assert_eq!((d.at, d.width), ((1.0, 1.0), 304.0));
        assert_eq!(Design::read(&json!({ "x": 0.2, "pieces": [] }), &b).unwrap().at, (0.2, 1.0));
    }

    #[test]
    fn alerts_know_which_way_is_bad() {
        let p = |m: &str, a| Piece { alert: Some(a), ..Piece::plain(m) };
        assert!(p("Performance.FPS", 60.0).alarmed(Some(59.0)) && !p("Performance.FPS", 60.0).alarmed(Some(60.0)));
        assert!(p("GPU.Usage.Total", 95.0).alarmed(Some(95.0)) && !p("GPU.Usage.Total", 95.0).alarmed(None));
        let gb = 1024f64.powi(3);
        assert!(p("GPU.Memory.Used", 11.0).alarmed(Some(11.5 * gb)) && !p("GPU.Memory.Used", 11.0).alarmed(Some(gb)));
    }
}
