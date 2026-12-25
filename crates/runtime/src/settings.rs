//! Lectura y cambio de la configuración desde otros programas. Nadie más escribe en el archivo.

use framelay_config::{
    Anchor, Config, ConfigError, Edit, Effective, GLOBAL, LIMITS, Origin, REFRESH_MS, edit, origins, read, save,
    to_value,
};
use framelay_hotkeys::Action;
use framelay_metrics::Category;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

pub struct Settings {
    path: PathBuf,
    /// Dos programas a la vez no deben pisarse los cambios.
    writing: Mutex<()>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Add { profile: String, exe: String },
    Remove { profile: String },
    Set { profile: String, key: String, value: Value },
    Unset { profile: String, key: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edits {
    edits: Vec<Request>,
    /// Solo comprueba si se podría guardar.
    #[serde(default)]
    check: bool,
}

/// 0.85 y no 0.8500000238418579.
fn short(v: f32) -> Value {
    v.to_string().parse::<f64>().map_or(Value::Null, Value::from)
}

/// Opciones vigentes con la clave que usa `edit`. Las teclas y frecuencias sin asignar van con `null`.
fn values(e: &Effective) -> Vec<(String, Value)> {
    let o = &e.overlay;
    let mut all = vec![
        ("visible".into(), json!(e.visible)),
        ("refresh_ms".into(), json!(e.period.map(|d| d.as_millis() as u64))),
        ("pages".into(), json!(e.pages)),
        ("page".into(), json!(e.pages[e.start].name)),
        ("overlay.position".into(), json!(o.position)),
        ("overlay.offset".into(), json!(o.offset)),
        ("overlay.font_size".into(), short(o.font_size)),
        ("overlay.scale".into(), short(o.scale)),
        ("overlay.opacity".into(), short(o.opacity)),
        ("graphs.enabled".into(), json!(e.graphs)),
        ("graphs.metrics".into(), json!(e.graph_metrics)),
    ];
    let name = |v: Value| v.as_str().unwrap_or_default().to_owned();
    for c in Category::ALL {
        let ms = e.category_periods.get(&c).map(|d| d.as_millis() as u64);
        all.push((format!("refresh.{}", name(json!(c))), json!(ms)));
    }
    for a in Action::ALL {
        all.push((format!("hotkeys.{}", name(json!(a))), json!(e.hotkeys.get(&a).map(ToString::to_string))));
    }
    all.extend(e.sources.iter().map(|(k, v)| (format!("sources.{k}"), json!(v))));
    all.extend(e.style.iter().map(|(k, v)| (format!("style.{k}"), json!(v))));
    all
}

impl Settings {
    pub fn new(path: PathBuf) -> Self {
        Self { path, writing: Mutex::new(()) }
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Todo lo necesario para dibujar un editor sin repetir reglas en la interfaz.
    pub fn read(&self) -> Result<Value, ConfigError> {
        let text = read(&self.path)?;
        let c = Config::parse(&text)?;
        let describe = |p: Option<&framelay_config::Profile>| -> Result<Value, ConfigError> {
            let e = c.effective(p);
            let mut all = values(&e);
            if p.is_none() {
                all.push(("disabled_sources".into(), json!(c.global.disabled_sources)));
                all.push(("auto_update".into(), json!(c.global.auto_update.unwrap_or(true))));
            }
            let keys: Vec<&str> = all.iter().map(|(k, _)| k.as_str()).collect();
            let from: Vec<Origin> = origins(&text, &e.name, &keys)?;
            let options: Map<_, _> =
                all.iter().zip(from).map(|((k, v), o)| (k.clone(), json!({ "value": v, "from": o }))).collect();
            let matches = p.map_or(&[][..], |p| &p.matches);
            Ok(json!({ "name": e.name, "match": matches, "game": e.game, "options": options }))
        };
        let profiles: Result<Vec<_>, _> =
            std::iter::once(None).chain(c.profiles.iter().map(Some)).map(describe).collect();
        let limits: Map<_, _> =
            LIMITS.iter().map(|(k, a, b)| (format!("overlay.{k}"), json!([short(*a), short(*b)]))).collect();
        let actions = Action::ALL.map(|a| json!({ "id": a, "description": a.description() }));
        Ok(json!({
            "global": GLOBAL,
            "profiles": profiles?,
            "choices": {
                "overlay.position": Anchor::ALL,
                "refresh_ms": REFRESH_MS,
                "limits": limits,
                "actions": actions,
                "categories": Category::ALL,
            },
        }))
    }

    /// Guarda todos los cambios o ninguno. Devuelve si ha escrito algo.
    pub fn edit(&self, args: &Value) -> Result<bool, String> {
        let r = Edits::deserialize(args).map_err(|e| format!("cambio no válido: {e}"))?;
        let one = |r| {
            Ok(match r {
                Request::Add { profile, exe } => Edit::Add { profile, exe },
                Request::Remove { profile } => Edit::Remove { profile },
                Request::Set { profile, key, value } => Edit::Set { profile, key, value: to_value(value)? },
                Request::Unset { profile, key } => Edit::Unset { profile, key },
            })
        };
        let run = || -> Result<bool, ConfigError> {
            let edits = r.edits.into_iter().map(one).collect::<Result<Vec<_>, ConfigError>>()?;
            let _only = self.lock();
            let old = read(&self.path)?;
            let new = edit(&old, &edits)?;
            if r.check || new == old {
                return Ok(false);
            }
            save(&self.path, &new).map(|_| true)
        };
        run().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("framelay-settings-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn set(profile: &str, key: &str, value: Value) -> Value {
        json!({ "op": "set", "profile": profile, "key": key, "value": value })
    }

    /// Lo que harán el editor de perfiles, el del overlay, el de teclas y el selector de métricas.
    #[test]
    fn an_editor_can_do_everything_without_knowing_the_file() {
        let d = dir("editor");
        let s = Settings::new(d.join("c.toml"));
        let option = |profile: usize, key: &str| s.read().unwrap()["profiles"][profile]["options"][key].clone();
        assert_eq!(option(0, "overlay.opacity"), json!({ "value": 0.85, "from": "own" }));
        let pages = json!([{ "name": "Mía", "metrics": ["GPU.Power", "CPU.Usage.Thread.*"] }]);
        let edits = [
            json!({ "op": "add", "profile": "Demo", "exe": "demo.exe" }),
            set("Demo", "pages", pages.clone()),
            set("Demo", "overlay.position", json!("bottom-right")),
            set("Demo", "overlay.offset", json!([-5, 20])),
            set("Demo", "hotkeys.next_page", json!("")),
            set("Demo", "style.color.value", json!("#00ff88")),
            set("Demo", "match", json!(["demo.exe", "otra.exe"])),
            set("Demo", "refresh.gpu", json!(250)),
            set("Global", "disabled_sources", json!(["amd-adlx"])),
        ];
        assert_eq!(s.edit(&json!({ "edits": edits, "check": true })), Ok(false));
        assert!(!d.join("c.toml").exists(), "comprobar no guarda");
        assert_eq!(s.edit(&json!({ "edits": edits })), Ok(true));
        let demo = &s.read().unwrap()["profiles"][1];
        assert_eq!((&demo["name"], &demo["match"]), (&json!("Demo"), &json!(["demo.exe", "otra.exe"])));
        for (key, value, from) in [
            ("pages", pages, "own"),
            ("overlay.position", json!("bottom-right"), "own"),
            ("overlay.offset", json!([-5, 20]), "own"),
            ("overlay.scale", json!(1.0), "global"),
            ("hotkeys.next_page", Value::Null, "own"),
            ("hotkeys.show_overlay", Value::Null, "default"),
            ("hotkeys.toggle_overlay", json!("Ctrl+Shift+F9"), "global"),
            ("style.color.value", json!("#00ff88"), "own"),
            ("refresh.gpu", json!(250), "own"),
            ("refresh.cpu", Value::Null, "default"),
        ] {
            assert_eq!(option(1, key), json!({ "value": value, "from": from }), "{key}");
        }
        assert_eq!(option(0, "disabled_sources")["value"], json!(["amd-adlx"]));
        let undo = json!({ "op": "unset", "profile": "Demo", "key": "hotkeys.next_page" });
        assert_eq!(s.edit(&json!({ "edits": [undo] })), Ok(true));
        assert_eq!(option(1, "hotkeys.next_page")["from"], "global");
        assert_eq!(s.edit(&json!({ "edits": [set("Demo", "refresh.gpu", json!(250))] })), Ok(false), "ya estaba");
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Todo lo que se lee se puede volver a escribir tal cual: las claves y los valores son los mismos.
    #[test]
    fn what_is_read_can_be_written_back() {
        let only_global = |k: &str| ["disabled_sources", "auto_update"].contains(&k);
        let d = dir("ida-y-vuelta");
        let s = Settings::new(d.join("c.toml"));
        s.edit(&json!({ "edits": [{ "op": "add", "profile": "Demo", "exe": "demo.exe" }] })).unwrap();
        let before = s.read().unwrap();
        let all = before["profiles"][0]["options"].as_object().unwrap();
        let edits: Vec<_> = all
            .iter()
            .filter(|(k, v)| !v["value"].is_null() && !only_global(k))
            .map(|(k, v)| set("Demo", k, v["value"].clone()))
            .collect();
        assert!(edits.len() > 12);
        s.edit(&json!({ "edits": edits })).unwrap();
        let after = s.read().unwrap();
        for (k, v) in all.iter().filter(|(k, _)| !only_global(k)) {
            assert_eq!(after["profiles"][1]["options"][k]["value"], v["value"], "{k}");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn wrong_changes_are_explained_and_save_nothing() {
        let d = dir("errores");
        let s = Settings::new(d.join("c.toml"));
        for (edits, expected) in [
            (json!([set("Nadie", "visible", json!(true))]), "Nadie"),
            (json!([set("Global", "overlay.scale", json!(50))]), "scale"),
            (json!([set("Global", "overlay.scale", Value::Null)]), "valor"),
            (json!([set("Global", "hotkeys.next_page", json!("Win+A"))]), "Windows"),
            (json!([set("Global", "color", json!("rojo"))]), "color"),
            (json!([{ "op": "format_disk" }]), "format_disk"),
            (json!("x"), "no válido"),
        ] {
            let e = s.edit(&json!({ "edits": edits })).unwrap_err();
            assert!(e.contains(expected), "{e}");
        }
        assert!(!d.join("c.toml").exists());
        std::fs::write(d.join("c.toml"), "roto").unwrap();
        assert!(s.read().is_err());
        assert!(s.edit(&json!({ "edits": [set("Global", "visible", json!(false))] })).is_err());
        assert_eq!(std::fs::read_to_string(d.join("c.toml")).unwrap(), "roto", "no se pisa lo que haya escrito a mano");
        std::fs::remove_dir_all(d).unwrap();
    }
}
