//! Cambios en el archivo que conservan los comentarios y el formato del usuario.

use crate::{Config, ConfigError, GLOBAL};
use serde::Serialize;
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value, value};

fn document(text: &str) -> Result<DocumentMut, ConfigError> {
    Config::parse(text)?;
    text.parse().map_err(|e: toml_edit::TomlError| ConfigError(e.to_string()))
}

/// Comprueba el resultado antes de devolverlo: nunca se guarda un archivo inválido.
fn finish(d: DocumentMut) -> Result<String, ConfigError> {
    let text = d.to_string();
    Config::parse(&text).map(|_| text)
}

/// Un cambio en el archivo.
#[derive(Clone, Debug)]
pub enum Edit {
    Add {
        profile: String,
        exe: String,
    },
    Remove {
        profile: String,
    },
    /// `key` como `overlay.position` o `sources.GPU.Power`.
    Set {
        profile: String,
        key: String,
        value: Value,
    },
    /// El perfil vuelve a heredar la opción del global.
    Unset {
        profile: String,
        key: String,
    },
}

/// Aplica todos los cambios o ninguno. Solo se comprueba el resultado final: así se pueden
/// intercambiar dos teclas, que por separado estarían repetidas a medio camino.
pub fn edit(text: &str, edits: &[Edit]) -> Result<String, ConfigError> {
    let mut d = document(text)?;
    for e in edits {
        match e {
            Edit::Add { profile, exe } => add(&mut d, profile, exe)?,
            Edit::Remove { profile } => remove(&mut d, profile)?,
            Edit::Set { profile, key, value } => set(&mut d, profile, key, value.clone())?,
            Edit::Unset { profile, key } => unset(&mut d, profile, key)?,
        }
    }
    finish(d)
}

/// Un valor de otro programa, como los escribe el archivo.
pub fn to_value(v: impl Serialize) -> Result<Value, ConfigError> {
    v.serialize(toml_edit::ser::ValueSerializer::new()).map_err(|e| ConfigError(format!("valor no válido: {e}")))
}

pub fn add_profile(text: &str, name: &str, executable: &str) -> Result<String, ConfigError> {
    edit(text, &[Edit::Add { profile: name.into(), exe: executable.into() }])
}

pub fn remove_profile(text: &str, name: &str) -> Result<String, ConfigError> {
    edit(text, &[Edit::Remove { profile: name.into() }])
}

/// Cambia una opción. El valor se escribe como en el archivo; un texto no necesita comillas.
pub fn set_option(text: &str, name: &str, key: &str, new: &str) -> Result<String, ConfigError> {
    let new = new.trim();
    let value = new.parse::<Value>().unwrap_or_else(|_| new.into());
    edit(text, &[Edit::Set { profile: name.into(), key: key.into(), value }])
}

pub fn unset_option(text: &str, name: &str, key: &str) -> Result<String, ConfigError> {
    edit(text, &[Edit::Unset { profile: name.into(), key: key.into() }])
}

fn add(d: &mut DocumentMut, name: &str, executable: &str) -> Result<(), ConfigError> {
    let mut t = Table::new();
    t["name"] = value(name);
    t["match"] = value(Array::from_iter([executable]));
    // Los comentarios del final del archivo van antes del perfil nuevo; si no, quedarían dentro de él.
    let end = d.trailing().as_str().unwrap_or_default().trim_end().to_owned();
    t.decor_mut().set_prefix(if end.is_empty() { "\n".into() } else { format!("{end}\n\n") });
    d.set_trailing("");
    let list = d.entry("profiles").or_insert(Item::ArrayOfTables(ArrayOfTables::new()));
    list.as_array_of_tables_mut()
        .ok_or_else(|| ConfigError("«profiles» debe escribirse como [[profiles]]".into()))?
        .push(t);
    Ok(())
}

fn remove(d: &mut DocumentMut, name: &str) -> Result<(), ConfigError> {
    let list = d.get_mut("profiles").and_then(Item::as_array_of_tables_mut);
    let list = list.ok_or_else(|| missing(name))?;
    let i = position(list, name).ok_or_else(|| missing(name))?;
    let above = |t: &Table| t.decor().prefix().and_then(|p| p.as_str()).unwrap_or_default().to_owned();
    let kept = list.get(i).map(above).unwrap_or_default();
    list.remove(i);
    // Los comentarios que tenía encima pueden no ser suyos: pasan a lo siguiente.
    if !kept.trim().is_empty() {
        if let Some(next) = list.get_mut(i) {
            let own = above(next);
            next.decor_mut().set_prefix(format!("{}\n{own}", kept.trim_end()));
        } else {
            let end = d.trailing().as_str().unwrap_or_default().to_owned();
            d.set_trailing(format!("{}\n{end}", kept.trim_end()));
        }
    }
    Ok(())
}

fn missing(name: &str) -> ConfigError {
    ConfigError(format!("no existe el perfil «{name}»"))
}

/// Sin distinguir mayúsculas: tampoco se admiten dos perfiles que solo difieran en eso.
fn position(list: &ArrayOfTables, name: &str) -> Option<usize> {
    let name = name.trim().to_lowercase();
    list.iter().position(|t| t.get("name").and_then(Item::as_str).is_some_and(|n| n.trim().to_lowercase() == name))
}

/// Grupos de opciones. El resto de la clave es un solo nombre: `sources.GPU.Power`.
const GROUPS: [&str; 6] = ["overlay", "graphs", "refresh", "sources", "hotkeys", "style"];

fn split(key: &str) -> (Option<&str>, &str) {
    match key.split_once('.') {
        Some((g, k)) if GROUPS.contains(&g) => (Some(g), k),
        _ => (None, key),
    }
}

/// La tabla de un perfil, o la del global.
fn table<'a>(d: &'a mut DocumentMut, name: &str) -> Result<&'a mut dyn TableLike, ConfigError> {
    if name.trim().eq_ignore_ascii_case(GLOBAL) {
        let t = d.entry("global").or_insert(Item::Table(Table::new())).as_table_like_mut();
        return t.ok_or_else(|| missing(name));
    }
    let list = d.get_mut("profiles").and_then(Item::as_array_of_tables_mut);
    let list = list.ok_or_else(|| missing(name))?;
    let i = position(list, name).ok_or_else(|| missing(name))?;
    list.get_mut(i).map(|t| t as &mut dyn TableLike).ok_or_else(|| missing(name))
}

fn set(d: &mut DocumentMut, name: &str, key: &str, mut v: Value) -> Result<(), ConfigError> {
    if key == "match" && v.is_str() {
        v = Array::from_iter([v]).into();
    }
    let (group, k) = split(key);
    if GROUPS.contains(&key) {
        return Err(ConfigError(format!("«{key}» agrupa varias opciones: indica una, como «{key}.…»")));
    }
    let mut t = table(d, name)?;
    if let Some(g) = group {
        let sub = t.entry(g).or_insert(Item::Value(InlineTable::new().into()));
        t = sub.as_table_like_mut().ok_or_else(|| ConfigError(format!("«{g}» debe ser una tabla")))?;
    }
    if key == "pages" {
        spread(&mut v, 0);
    }
    if let Some(old) = t.get(k).and_then(Item::as_value) {
        // Conserva el comentario que hubiera al final de la línea.
        *v.decor_mut() = old.decor().clone();
    }
    // `insert` respetaría el valor anterior, pero no lo que rodea a la clave.
    match t.get_mut(k) {
        Some(i) => *i = Item::Value(v),
        None => drop(t.insert(k, Item::Value(v))),
    }
    Ok(())
}

/// Una línea por página y por pieza: en una sola no habría quien lo leyera.
fn spread(v: &mut Value, depth: usize) {
    if let Some(t) = v.as_inline_table_mut() {
        t.iter_mut().for_each(|(_, v)| spread(v, depth));
    }
    let Some(a) = v.as_array_mut().filter(|a| !a.is_empty() && a.iter().all(Value::is_inline_table)) else { return };
    for v in a.iter_mut() {
        v.decor_mut().set_prefix(format!("\n{}", "  ".repeat(depth + 1)));
        v.decor_mut().set_suffix("");
        spread(v, depth + 1);
    }
    a.set_trailing_comma(true);
    a.set_trailing(format!("\n{}", "  ".repeat(depth)));
}

fn unset(d: &mut DocumentMut, name: &str, key: &str) -> Result<(), ConfigError> {
    let t = table(d, name)?;
    let (group, k) = split(key);
    let removed = match group {
        None => t.remove(k),
        Some(g) => {
            let sub = t.get_mut(g).and_then(Item::as_table_like_mut);
            let (removed, empty) = sub.map_or((None, false), |s| (s.remove(k), s.is_empty()));
            // Una tabla con cabecera propia puede llevar comentarios: esa se deja.
            if empty && t.get(g).is_some_and(Item::is_inline_table) {
                t.remove(g);
            }
            removed
        }
    };
    removed.map(drop).ok_or_else(|| ConfigError(format!("«{name}» no tiene «{key}» propio")))
}

/// De dónde sale el valor vigente de una opción.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Own,
    Global,
    Default,
}

pub fn origin(text: &str, name: &str, key: &str) -> Result<Origin, ConfigError> {
    Ok(origins(text, name, &[key])?[0])
}

/// Lo mismo con varias opciones de un perfil, en su orden.
pub fn origins(text: &str, name: &str, keys: &[&str]) -> Result<Vec<Origin>, ConfigError> {
    let mut d = document(text)?;
    let mut has = |name: &str, key: &str| -> Result<bool, ConfigError> {
        let (t, (group, k)) = (table(&mut d, name)?, split(key));
        Ok(match group {
            None => t.contains_key(k),
            Some(g) => t.get(g).and_then(Item::as_table_like).is_some_and(|s| s.contains_key(k)),
        })
    };
    let one = |k: &&str| {
        Ok(match (has(name, k)?, has(GLOBAL, k)?) {
            (true, _) => Origin::Own,
            (_, true) => Origin::Global,
            _ => Origin::Default,
        })
    };
    keys.iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TEMPLATE;

    #[test]
    fn add_and_remove_keep_comments() {
        let one = add_profile(TEMPLATE, "Demo «1»", r"C:\Juegos\demo.exe").unwrap();
        assert!(one.contains("# Configuración de Framelay"));
        let c = Config::parse(&one).unwrap();
        assert_eq!(c.find("otro.exe", Some(r"c:\juegos\DEMO.exe")).unwrap().name, "Demo «1»");
        assert!(one.find("# overlay = {") < one.find("[[profiles]]\nname = \"Demo"), "al final del archivo:\n{one}");
        let two = add_profile(&one, "B", "b.exe").unwrap();
        assert!(two.find("Demo «1»") < two.find("name = \"B\""));
        let back = remove_profile(&two, "Demo «1»").unwrap();
        assert_eq!(Config::parse(&back).unwrap().profiles.len(), 1);
        assert!(back.contains("# Ejemplo de perfil"));
        assert!(back.find("# Ejemplo de perfil") < back.find("name = \"B\""), "{back}");
        let none = remove_profile(&back, "b").unwrap();
        assert_eq!(none.trim(), TEMPLATE.trim(), "queda como al principio");
    }

    #[test]
    fn invalid_edits_change_nothing() {
        let one = add_profile(TEMPLATE, "A", "a.exe").unwrap();
        assert!(add_profile(&one, "A", "b.exe").is_err());
        assert!(add_profile(&one, "B", "A.EXE").is_err());
        assert!(add_profile(&one, "B", "sin-extension").is_err());
        assert!(remove_profile(&one, "Z").is_err());
        assert!(remove_profile(TEMPLATE, "A").is_err());
    }

    #[test]
    fn options_change_without_touching_the_rest() {
        let t = add_profile(TEMPLATE, "Demo", "demo.exe").unwrap();
        let mut t = t.replace("opacity = 0.85", "opacity = 0.85 # a mi gusto");
        for (name, key, v) in [
            ("demo", "overlay.position", "bottom-right"),
            ("Demo", "overlay.scale", "1.5"),
            ("Demo", "visible", "false"),
            ("Demo", "refresh.gpu", "250"),
            ("Demo", "sources.GPU.Temperature.Core", "windows-d3dkmt"),
            ("Demo", "hotkeys.toggle_overlay", "Ctrl+Alt+F5"),
            ("Demo", "pages", "[{ name = 'A', metrics = ['GPU.Power', 'CPU.Usage.Total'] }]"),
            ("Demo", "match", "otro.exe"),
            ("global", "overlay.opacity", "0.5"),
        ] {
            t = set_option(&t, name, key, v).unwrap_or_else(|e| panic!("{key}: {e}"));
        }
        assert!(t.contains("opacity = 0.5 # a mi gusto") && t.contains("# Milisegundos"), "{t}");
        let c = Config::parse(&t).unwrap();
        let e = c.effective(c.find("OTRO.exe", None));
        assert_eq!((e.name.as_str(), e.visible, e.overlay.scale, e.overlay.opacity), ("Demo", false, 1.5, 0.5));
        assert_eq!(e.overlay.position, crate::Anchor::BottomRight);
        assert_eq!(e.pages[0].metrics, ["GPU.Power", "CPU.Usage.Total"], "en el orden escrito");
        assert_eq!(e.sources["GPU.Temperature.Core"], "windows-d3dkmt");
        assert_eq!(e.hotkeys[&framelay_hotkeys::Action::ToggleOverlay].to_string(), "Ctrl+Alt+F5");
        assert_eq!(c.effective(None).overlay.position, crate::Anchor::TopLeft, "el global no cambia");

        let from = |t: &str, k| origin(t, "Demo", k).unwrap();
        assert_eq!(from(&t, "overlay.scale"), Origin::Own);
        assert_eq!(from(&t, "overlay.opacity"), Origin::Global);
        assert_eq!(from(&t, "refresh_ms"), Origin::Default);
        t = unset_option(&t, "Demo", "refresh.gpu").unwrap();
        assert_eq!(from(&t, "refresh.gpu"), Origin::Default);
        assert!(!t.contains("refresh = {}") && !t.contains("refresh = { }"), "{t}");
        t = unset_option(&t, "Demo", "overlay.scale").unwrap();
        assert_eq!(from(&t, "overlay.scale"), Origin::Global);
        assert_eq!(from(&t, "overlay.position"), Origin::Own);
    }

    #[test]
    fn groups_with_their_own_header() {
        let t = "version = 1\n[[profiles]]\nname = \"A\" # yo\n[profiles.overlay]\n# margen\nscale = 2.0\n";
        let t = set_option(t, "A", "overlay.scale", "3").unwrap();
        let t = set_option(&t, "A", "visible", "false").unwrap();
        let t = set_option(&t, "Global", "overlay.scale", "1.5").unwrap();
        let c = Config::parse(&t).unwrap();
        let a = c.effective(c.profile("A"));
        assert_eq!((a.overlay.scale, a.visible, c.effective(None).overlay.scale), (3.0, false, 1.5));
        let t = unset_option(&t, "A", "overlay.scale").unwrap();
        assert!(t.contains("# yo") && t.contains("[profiles.overlay]"), "{t}");
        assert_eq!(Config::parse(&t).unwrap().effective(c.profile("A")).name, "A");
    }

    #[test]
    fn wrong_options_are_refused() {
        let t = add_profile(TEMPLATE, "Demo", "demo.exe").unwrap();
        for (key, v, expected) in [
            ("opacidad", "1", "opacidad"),
            ("overlay.opacity", "7", "opacity"),
            ("overlay.position", "centro", "centro"),
            ("overlay", "{ scale = 2.0 }", "agrupa"),
            ("refresh_ms", "333", "333"),
            ("refresh.gpu", "333", "333"),
            ("hotkeys.next_page", "Ctrl+Shift+F9", "Demo"),
            ("hotkeys.bailar", "F1", "bailar"),
            ("sources.GPU.*", "nvml", "GPU.*"),
            ("name", "Global", "reservado"),
            ("pages", "[]", "página"),
        ] {
            let e = set_option(&t, "Demo", key, v).expect_err(key).0;
            assert!(e.contains(expected), "{key}: {e}");
        }
        assert!(set_option(&t, "Nadie", "visible", "true").unwrap_err().0.contains("Nadie"));
        assert!(set_option(&t, "Global", "name", "X").is_err());
        assert!(unset_option(&t, "Demo", "visible").is_err(), "no es propio");
        assert!(unset_option(&t, "Demo", "name").is_err(), "un perfil no puede quedarse sin nombre");
        assert!(origin(&t, "Nadie", "visible").is_err());
    }

    #[test]
    fn a_design_is_written_so_that_it_can_be_read() {
        let v = r#"[{ name = "A", metrics = ["GPU.Power"], design = { width = 300, pieces = [{ kind = "big" }, { kind = "sep" }] } }]"#;
        let t = set_option("version = 1\n", "Global", "pages", v).unwrap();
        assert!(t.contains("\n    { kind = \"big\" },\n    { kind = \"sep\" },\n  ] } },\n]"), "{t}");
        assert_eq!(set_option(&t, "Global", "pages", v).unwrap(), t, "guardar lo mismo no cambia nada");
    }

    #[test]
    fn several_edits_are_one() {
        let set = |k: &str, v: &str| Edit::Set { profile: "Global".into(), key: k.into(), value: v.into() };
        let (a, b) = ("hotkeys.toggle_overlay", "hotkeys.next_page");
        assert!(edit(TEMPLATE, &[set(a, "Ctrl+Shift+F10")]).is_err(), "repetida");
        let t = edit(TEMPLATE, &[set(a, "Ctrl+Shift+F10"), set(b, "Ctrl+Shift+F9")]).unwrap();
        let keys = Config::parse(&t).unwrap().effective(None).hotkeys;
        assert_eq!(keys[&framelay_hotkeys::Action::NextPage].to_string(), "Ctrl+Shift+F9");
        let new = |n: &str| Edit::Add { profile: n.into(), exe: format!("{n}.exe") };
        assert!(edit(TEMPLATE, &[new("A"), set("overlay.scale", "mucho")]).is_err(), "o todos o ninguno");
        let value = to_value(vec![("x", 1.5)]).unwrap();
        let style = Edit::Set { profile: "A".into(), key: "style.label.color".into(), value: "#fff".into() };
        let t = edit(TEMPLATE, &[new("A"), style]).unwrap();
        assert_eq!(
            origins(&t, "A", &["style.label.color", "visible", "game"]).unwrap(),
            [Origin::Own, Origin::Global, Origin::Default]
        );
        assert_eq!(value.to_string(), "[[\"x\", 1.5]]");
        assert!(to_value(None::<u8>).is_err(), "«nada» no se puede guardar: para eso está Unset");
    }
}
