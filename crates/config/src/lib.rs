//! Configuración y perfiles. Un perfil solo guarda lo que cambia respecto al global.

mod edit;
mod file;

pub use edit::{Edit, Origin, add_profile, edit, origin, origins, remove_profile, set_option, to_value, unset_option};
pub use file::{Change, ConfigFile, default_path, read, save};

use framelay_hotkeys::{Action, Chord};
use framelay_metrics::Category;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt, time::Duration};

pub const VERSION: u32 = 1;
pub const GLOBAL: &str = "Global";
pub const REFRESH_MS: [u32; 5] = [100, 250, 500, 1000, 2000];
/// Opciones numéricas del overlay: nombre, mínimo y máximo.
pub const LIMITS: [(&str, f32, f32); 3] = [("font_size", 8.0, 96.0), ("scale", 0.5, 4.0), ("opacity", 0.1, 1.0)];
/// Archivo inicial, comentado para poder editarlo a mano.
pub const TEMPLATE: &str = include_str!("../default.toml");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];
}

/// Valor de [`Profile::style`] o de [`Page::design`]. El motor lo transmite sin interpretarlo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Style {
    Flag(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    List(Vec<Style>),
    Table(BTreeMap<String, Style>),
}

impl Style {
    fn finite(&self) -> bool {
        match self {
            Self::Number(n) => n.is_finite(),
            Self::List(l) => l.iter().all(Self::finite),
            Self::Table(t) => t.values().all(Self::finite),
            _ => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub name: String,
    /// En el orden en que se muestran. Véase [`Selector`].
    pub metrics: Vec<String>,
    /// Cómo se colocan. Lo entienden el overlay y la interfaz; sin él, deciden ellos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<Style>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct OverlayOptions {
    pub position: Option<Anchor>,
    pub offset: Option<[i32; 2]>,
    pub font_size: Option<f32>,
    pub scale: Option<f32>,
    pub opacity: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GraphOptions {
    pub enabled: Option<bool>,
    pub metrics: Option<Vec<String>>,
}

/// Perfil tal como se escribe en el archivo. `[global]` usa la misma forma, sin nombre ni ejecutables.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Profile {
    pub name: String,
    /// Nombre del ejecutable (`juego.exe`) o ruta completa.
    #[serde(rename = "match")]
    pub matches: Vec<String>,
    /// Obliga a tratarlo, o no, como un juego.
    pub game: Option<bool>,
    pub visible: Option<bool>,
    pub refresh_ms: Option<u32>,
    pub refresh: BTreeMap<Category, u32>,
    pub pages: Option<Vec<Page>>,
    /// Nombre de la página con la que se empieza. Si no existe, la primera.
    pub page: Option<String>,
    pub overlay: OverlayOptions,
    pub graphs: GraphOptions,
    /// Métrica → proveedor preferido.
    pub sources: BTreeMap<String, String>,
    /// Fuentes que no deben usarse. Solo en `[global]`: no dependen del juego.
    pub disabled_sources: Vec<String>,
    /// Buscar e instalar versiones nuevas. Solo en `[global]`. Si no se dice nada, sí.
    pub auto_update: Option<bool>,
    /// Aspecto: colores, tipos de letra… Lo entienden el overlay y la interfaz, no el motor, así
    /// que pueden añadir opciones sin cambiarlo.
    pub style: BTreeMap<String, Style>,
    /// Acción → combinación. Una cadena vacía desactiva la acción.
    pub hotkeys: BTreeMap<Action, String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub global: Profile,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Overlay {
    pub position: Anchor,
    pub offset: [i32; 2],
    pub font_size: f32,
    pub scale: f32,
    pub opacity: f32,
}

/// Perfil completo: global + específico, ya validado.
#[derive(Clone, Debug, PartialEq)]
pub struct Effective {
    pub name: String,
    pub game: Option<bool>,
    pub visible: bool,
    pub period: Option<Duration>,
    pub category_periods: BTreeMap<Category, Duration>,
    pub pages: Vec<Page>,
    /// Página con la que se empieza.
    pub start: usize,
    pub overlay: Overlay,
    pub graphs: bool,
    pub graph_metrics: Vec<String>,
    pub sources: BTreeMap<String, String>,
    pub style: BTreeMap<String, Style>,
    pub hotkeys: BTreeMap<Action, Chord>,
}

/// Un valor sencillo tal como se escribe en el archivo, sin comillas.
fn plain(v: impl Serialize) -> String {
    let v = v.serialize(toml_edit::ser::ValueSerializer::new()).map(|v| v.to_string());
    v.unwrap_or_default().trim_matches('"').into()
}

impl Effective {
    /// Cada opción vigente con la clave que usa [`set_option`], en texto para leer.
    pub fn options(&self) -> Vec<(String, String)> {
        let ms = |d: Duration| format!("{} ms", d.as_millis());
        let mut all: Vec<(String, String)> = vec![];
        let mut add = |k: &str, v: String| all.push((k.into(), v));
        add("visible", plain(self.visible));
        add("refresh_ms", self.period.map_or("la recomendada por cada fuente".into(), ms));
        self.category_periods.iter().for_each(|(c, d)| add(&format!("refresh.{}", plain(c)), ms(*d)));
        let pages: Vec<_> = self.pages.iter().map(|p| format!("{}: {}", p.name, p.metrics.join(", "))).collect();
        add("pages", pages.join("\n"));
        add("page", self.pages[self.start].name.clone());
        let o = &self.overlay;
        add("overlay.position", plain(o.position));
        add("overlay.offset", format!("[{}, {}]", o.offset[0], o.offset[1]));
        add("overlay.font_size", o.font_size.to_string());
        add("overlay.scale", o.scale.to_string());
        add("overlay.opacity", o.opacity.to_string());
        add("graphs.enabled", plain(self.graphs));
        add("graphs.metrics", self.graph_metrics.join(", "));
        self.sources.iter().for_each(|(m, p)| add(&format!("sources.{m}"), p.clone()));
        self.style.iter().for_each(|(k, v)| add(&format!("style.{k}"), plain(v)));
        self.hotkeys.iter().for_each(|(a, c)| add(&format!("hotkeys.{}", plain(a)), c.to_string()));
        all
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigError(pub String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

/// Referencia a una métrica dentro de un perfil:
/// `GPU.Power` (dispositivo principal), `Storage.Temperature@*` (todos),
/// `GPU.Power@pci:01:00.0` (uno concreto) o `CPU.Usage.Thread.*` (familia).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Selector {
    pub metric: String,
    pub device: DeviceChoice,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DeviceChoice {
    Main,
    All,
    Id(String),
}

impl Selector {
    pub fn parse(s: &str) -> Option<Self> {
        let (metric, device) = match s.split_once('@') {
            None => (s, DeviceChoice::Main),
            Some((m, "*")) => (m, DeviceChoice::All),
            Some((_, "")) => return None,
            Some((m, d)) => (m, DeviceChoice::Id(d.into())),
        };
        let body = metric.strip_suffix(".*").unwrap_or(metric);
        let ok = body.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()));
        ok.then(|| Self { metric: metric.into(), device })
    }

    pub fn matches_metric(&self, metric: &str) -> bool {
        match self.metric.strip_suffix('*') {
            Some(prefix) => metric.starts_with(prefix),
            None => metric == self.metric,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::parse(TEMPLATE).expect("la plantilla incluida es válida")
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let c: Self = toml_edit::de::from_str(text).map_err(|e| ConfigError(e.to_string().trim().to_owned()))?;
        c.validate()?;
        Ok(c)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: String| Err(ConfigError(m));
        if self.version != VERSION {
            return bad(format!("versión {} no compatible; se esperaba {VERSION}", self.version));
        }
        if !self.global.matches.is_empty() || !self.global.name.is_empty() || self.global.game.is_some() {
            return bad("[global] no puede llevar «name», «match» ni «game»".into());
        }
        let (mut names, mut matches) = (vec![GLOBAL.to_lowercase()], BTreeMap::new());
        self.global.validate(GLOBAL)?;
        for p in &self.profiles {
            let n = p.name.trim();
            if n.is_empty() {
                return bad("hay un perfil sin «name»".into());
            }
            if !p.disabled_sources.is_empty() {
                return bad(format!("«{n}»: «disabled_sources» solo puede ir en [global]"));
            }
            if p.auto_update.is_some() {
                return bad(format!("«{n}»: «auto_update» solo puede ir en [global]"));
            }
            if names.contains(&n.to_lowercase()) {
                return bad(format!("el perfil «{n}» está repetido o usa un nombre reservado"));
            }
            names.push(n.to_lowercase());
            for m in &p.matches {
                let key = normalize(m);
                if !key.ends_with(".exe") {
                    return bad(format!("«{n}»: «{m}» debe ser un ejecutable .exe o su ruta completa"));
                }
                if let Some(other) = matches.insert(key, n) {
                    return bad(format!("«{m}» aparece en «{other}» y en «{n}»"));
                }
            }
            p.validate(n)?;
        }
        for p in std::iter::once(None).chain(self.profiles.iter().map(Some)) {
            let name = p.map_or(GLOBAL, |p| &p.name);
            let mut used: BTreeMap<Chord, Action> = BTreeMap::new();
            for (a, c) in self.chords(p) {
                if let Some(b) = used.insert(c, a) {
                    return bad(format!(
                        "«{name}»: {c} está asignada a «{}» y a «{}»",
                        b.description(),
                        a.description()
                    ));
                }
            }
        }
        Ok(())
    }

    fn chords(&self, p: Option<&Profile>) -> BTreeMap<Action, Chord> {
        let mut all = self.global.hotkeys.clone();
        all.extend(p.iter().flat_map(|p| p.hotkeys.clone()));
        // Las cadenas vacías desactivan; las demás ya están validadas.
        all.into_iter().filter_map(|(a, c)| Some((a, c.parse().ok()?))).collect()
    }

    /// Perfil para un ejecutable. La ruta completa gana al nombre del archivo.
    pub fn find(&self, exe: &str, path: Option<&str>) -> Option<&Profile> {
        let by = |key: String| self.profiles.iter().find(|p| p.matches.iter().any(|m| normalize(m) == key));
        path.and_then(|p| by(normalize(p))).or_else(|| by(normalize(exe)))
    }

    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    pub fn effective(&self, p: Option<&Profile>) -> Effective {
        let g = &self.global;
        let blank = Profile::default();
        let x = p.unwrap_or(&blank);
        macro_rules! pick {
            ($($f:ident).+, $default:expr) => { x.$($f).+.clone().or_else(|| g.$($f).+.clone()).unwrap_or_else(|| $default) };
        }
        let ms = |v: u32| Duration::from_millis(v as u64);
        // Un `refresh_ms` propio del perfil sustituye también a las excepciones globales.
        let mut categories = if x.refresh_ms.is_some() { BTreeMap::new() } else { g.refresh.clone() };
        categories.extend(x.refresh.clone());
        let mut sources = g.sources.clone();
        sources.extend(x.sources.clone());
        let mut style = g.style.clone();
        style.extend(x.style.clone());
        let pages = pick!(pages, default_pages());
        let first = x.page.as_ref().or(g.page.as_ref());
        Effective {
            start: pages.iter().position(|p| Some(&p.name) == first).unwrap_or(0),
            pages,
            name: p.map_or(GLOBAL.into(), |p| p.name.clone()),
            game: x.game,
            visible: pick!(visible, true),
            period: x.refresh_ms.or(g.refresh_ms).map(ms),
            category_periods: categories.into_iter().map(|(c, v)| (c, ms(v))).collect(),
            overlay: Overlay {
                position: pick!(overlay.position, Anchor::TopLeft),
                offset: pick!(overlay.offset, [16, 16]),
                font_size: pick!(overlay.font_size, 16.0),
                scale: pick!(overlay.scale, 1.0),
                opacity: pick!(overlay.opacity, 0.85),
            },
            graphs: pick!(graphs.enabled, false),
            graph_metrics: pick!(graphs.metrics, vec!["Performance.Frametime".into()]),
            sources,
            style,
            hotkeys: self.chords(p),
        }
    }
}

fn default_pages() -> Vec<Page> {
    let metrics = ["Performance.FPS", "GPU.Usage.Total", "CPU.Usage.Total", "Memory.Usage"];
    vec![Page { name: "Juego".into(), metrics: metrics.map(String::from).to_vec(), design: None }]
}

fn normalize(m: &str) -> String {
    m.trim().replace('/', "\\").to_lowercase()
}

impl Profile {
    fn validate(&self, name: &str) -> Result<(), ConfigError> {
        let bad = |m: String| Err(ConfigError(format!("«{name}»: {m}")));
        for v in self.refresh_ms.iter().chain(self.refresh.values()) {
            if !REFRESH_MS.contains(v) {
                return bad(format!("frecuencia {v} ms no válida; opciones: {REFRESH_MS:?}"));
            }
        }
        let o = &self.overlay;
        for ((what, min, max), v) in LIMITS.into_iter().zip([o.font_size, o.scale, o.opacity]) {
            if v.is_some_and(|v| !(min..=max).contains(&v)) {
                return bad(format!("{what} debe estar entre {min} y {max}"));
            }
        }
        if self.pages.as_ref().is_some_and(|v| v.is_empty() || v.iter().any(|p| p.metrics.is_empty())) {
            return bad("hace falta al menos una página, y cada una con alguna métrica".into());
        }
        if self.pages.iter().flatten().filter_map(|p| p.design.as_ref()).any(|d| !d.finite()) {
            return bad("un diseño tiene un número no válido".into());
        }
        let shown = self.pages.iter().flatten().flat_map(|p| &p.metrics).chain(self.graphs.metrics.iter().flatten());
        for m in shown {
            if Selector::parse(m).is_none() {
                return bad(format!("métrica mal escrita: «{m}»"));
            }
        }
        for m in self.sources.keys() {
            // La preferencia es por métrica, para todos los dispositivos.
            if !Selector::parse(m).is_some_and(|s| s.device == DeviceChoice::Main && !m.contains('*')) {
                return bad(format!("la fuente se elige para una métrica concreta, sin «@» ni «*»: «{m}»"));
            }
        }
        for (k, v) in &self.style {
            let plain = |c: char| c.is_ascii_alphanumeric() || "_-.".contains(c);
            if k.is_empty() || !k.chars().all(plain) || !v.finite() {
                return bad(format!("estilo mal escrito: «{k}»"));
            }
        }
        for (a, c) in &self.hotkeys {
            if let Err(e) = c.parse::<Chord>().map(drop).or_else(|e| if c.is_empty() { Ok(()) } else { Err(e) }) {
                return bad(format!("tecla de «{}» ({c}): {e}", a.description()));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(body: &str) -> Result<Config, ConfigError> {
        Config::parse(&format!("version = 1\n{body}"))
    }

    const TWO: &str = r#"
[global]
refresh_ms = 1000
refresh = { gpu = 500 }
hotkeys = { toggle_overlay = "Ctrl+Shift+F9", next_page = "Ctrl+Shift+F10" }
[global.overlay]
opacity = 0.5
[[profiles]]
name = "Juego"
match = ["Juego.exe"]
visible = false
overlay = { position = "bottom-right" }
hotkeys = { next_page = "" }
[[profiles]]
name = "Otra copia"
match = ["D:/Demo/Juego.exe"]
refresh_ms = 250
"#;

    #[test]
    fn profile_inherits_only_what_it_does_not_set() {
        let c = cfg(TWO).unwrap();
        let e = c.effective(c.find("JUEGO.EXE", Some(r"C:\X\juego.exe")));
        assert_eq!((e.name.as_str(), e.visible, e.overlay.opacity), ("Juego", false, 0.5));
        assert_eq!(e.overlay.position, Anchor::BottomRight);
        assert_eq!(e.hotkeys.keys().copied().collect::<Vec<_>>(), [Action::ToggleOverlay]);
        assert_eq!(e.category_periods[&Category::Gpu], Duration::from_millis(500));
    }

    #[test]
    fn full_path_beats_file_name_and_unknown_uses_global() {
        let c = cfg(TWO).unwrap();
        let p = c.find("juego.exe", Some(r"d:\demo\JUEGO.exe")).unwrap();
        assert_eq!(p.name, "Otra copia");
        let e = c.effective(Some(p));
        assert_eq!(e.period, Some(Duration::from_millis(250)));
        assert!(e.category_periods.is_empty(), "la frecuencia del perfil sustituye a las excepciones globales");
        assert!(c.find("desconocido.exe", None).is_none());
        assert_eq!(c.effective(None).name, GLOBAL);
    }

    #[test]
    fn mistakes_are_explained() {
        for (body, expected) in [
            ("[global]\nopacidad = 1", "opacidad"),
            ("[global]\nrefresh_ms = 333", "333"),
            ("[global]\nmatch = [\"a.exe\"]", "[global]"),
            ("[global]\npages = []", "página"),
            ("[global]\noverlay = { opacity = 0.0 }", "opacity"),
            ("[global]\noverlay = { scale = nan }", "scale"),
            ("[global]\ngraphs = { metrics = [\"GPU..Power\"] }", "GPU..Power"),
            ("[global]\nsources = { \"GPU.Power@*\" = \"nvml\" }", "GPU.Power@*"),
            ("[global]\nhotkeys = { next_page = \"F12\" }", "depurador"),
            ("[global]\nhotkeys = { next_page = \"F1\", toggle_graphs = \"F1\" }", "F1"),
            ("[[profiles]]\nmatch = [\"a.exe\"]", "name"),
            ("[[profiles]]\nname = \"global\"", "reservado"),
            ("[[profiles]]\nname = \"A\"\nmatch = [\"carpeta\"]", ".exe"),
            ("[[profiles]]\nname=\"A\"\nmatch=[\"x.exe\"]\n[[profiles]]\nname=\"B\"\nmatch=[\"X.EXE\"]", "«A»"),
            ("[global", "line 2"),
        ] {
            let e = cfg(body).unwrap_err().0;
            assert!(e.contains(expected), "{body} → {e}");
        }
        assert!(Config::parse("version = 9").unwrap_err().0.contains('9'));
        assert!(Config::parse("").is_err());
    }

    #[test]
    fn profile_hotkey_cannot_collide_with_an_inherited_one() {
        let e = cfg("[global]\nhotkeys={next_page=\"F1\"}\n[[profiles]]\nname=\"A\"\nhotkeys={toggle_graphs=\"F1\"}");
        assert!(e.unwrap_err().0.contains("«A»"));
    }

    #[test]
    fn selectors() {
        let s = |t| Selector::parse(t);
        assert_eq!(s("GPU.Power").unwrap().device, DeviceChoice::Main);
        assert_eq!(s("Storage.Temperature@*").unwrap().device, DeviceChoice::All);
        assert_eq!(s("GPU.Power@pci:01:00.0").unwrap().device, DeviceChoice::Id("pci:01:00.0".into()));
        let f = s("CPU.Usage.Thread.*").unwrap();
        assert!(f.matches_metric("CPU.Usage.Thread.3") && !f.matches_metric("CPU.Usage.Total"));
        assert!(!s("GPU.Power").unwrap().matches_metric("GPU.Power.Limit"));
        for bad in ["", ".", "GPU.", "GPU Power", "GPU.Power@", "*", "GPU.*.X"] {
            assert_eq!(s(bad), None, "{bad}");
        }
    }

    #[test]
    fn template_is_valid() {
        let c = Config::default();
        assert!(c.effective(None).hotkeys.len() >= 4);
        assert!(c.profiles.is_empty());
    }

    #[test]
    fn options_use_the_same_keys_as_the_file() {
        let c = cfg(TWO).unwrap();
        let all = c.effective(c.profile("Juego")).options();
        let get = |k: &str| all.iter().find(|o| o.0 == k).map(|o| o.1.as_str());
        assert_eq!(get("overlay.position"), Some("bottom-right"));
        assert_eq!((get("overlay.opacity"), get("visible")), (Some("0.5"), Some("false")));
        assert_eq!((get("refresh.gpu"), get("refresh_ms")), (Some("500 ms"), Some("1000 ms")));
        assert_eq!((get("hotkeys.toggle_overlay"), get("hotkeys.next_page")), (Some("Ctrl+Shift+F9"), None));
        for (k, _) in &all {
            origin(&format!("version = 1\n{TWO}"), "Juego", k).unwrap();
        }
    }

    #[test]
    fn pages_carry_their_design_and_one_is_the_first() {
        let c = cfg("[global]\npage = \"B\"\npages = [{ name = \"A\", metrics = [\"GPU.Power\"] }, \
                     { name = \"B\", metrics = [\"GPU.Power\"], design = { width = 300, pieces = [{ kind = \"big\" }] } }]\n\
                     [[profiles]]\nname = \"Otro\"\npage = \"no existe\"\n")
        .unwrap();
        let e = c.effective(None);
        assert_eq!((e.start, c.effective(c.profile("Otro")).start), (1, 0));
        assert_eq!(e.pages[0].design, None);
        assert!(matches!(&e.pages[1].design, Some(Style::Table(t)) if t["width"] == Style::Integer(300)));
        let bad = "[global]\npages = [{ name = \"A\", metrics = [\"GPU.Power\"], design = { x = nan } }]\n";
        assert!(cfg(bad).unwrap_err().0.contains("diseño"));
    }

    #[test]
    fn styles_are_merged_and_only_the_global_disables_sources() {
        let c = cfg("[global]\ndisabled_sources = [\"x\"]\nstyle = { color = \"#fff\", \"label.bold\" = true }\n\
                     [[profiles]]\nname = \"A\"\nstyle = { color = \"#f00\", shadow = [1, 2.5] }\n")
        .unwrap();
        let e = c.effective(c.profile("A"));
        assert_eq!(
            serde::Serialize::serialize(&e.style, toml_edit::ser::ValueSerializer::new()).unwrap().to_string(),
            "{ color = \"#f00\", \"label.bold\" = true, shadow = [1, 2.5] }"
        );
        assert_eq!(c.effective(None).style["color"], Style::Text("#fff".into()));
        assert_eq!(c.global.disabled_sources, ["x"]);
        assert!(cfg("[global]\nstyle = { a = { b = inf } }\n").is_err());
        assert!(cfg("[[profiles]]\nname = \"A\"\ndisabled_sources = [\"x\"]\n").unwrap_err().0.contains("[global]"));
        assert_eq!(cfg("[global]\nauto_update = false\n").unwrap().global.auto_update, Some(false));
        assert!(cfg("[[profiles]]\nname = \"A\"\nauto_update = true\n").unwrap_err().0.contains("[global]"));
        assert!(cfg("[global]\nstyle = { a = nan }\n").is_err() && cfg("[global]\nstyle = { \"a b\" = 1 }\n").is_err());
    }
}
