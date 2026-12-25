//! Lectura de la configuración que envía el motor. Las reglas las pone él: aquí no se repiten.

use serde_json::{Value, json};

pub const GLOBAL: &str = "Global";

#[derive(Clone, Default)]
pub struct Config(pub Value);

impl Config {
    pub fn profiles(&self) -> impl Iterator<Item = &Value> {
        self.0["profiles"].as_array().into_iter().flatten()
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.profiles().filter_map(|p| p["name"].as_str())
    }

    pub fn profile(&self, name: &str) -> Option<&Value> {
        self.profiles().find(|p| p["name"] == name)
    }

    /// Valor vigente, propio o heredado.
    pub fn get(&self, profile: &str, key: &str) -> &Value {
        self.profile(profile).map_or(&Value::Null, |p| &p["options"][key]["value"])
    }

    pub fn own(&self, profile: &str, key: &str) -> bool {
        self.profile(profile).is_some_and(|p| p["options"][key]["from"] == "own")
    }

    pub fn number(&self, profile: &str, key: &str, default: f64) -> f64 {
        self.get(profile, key).as_f64().unwrap_or(default)
    }

    /// Anota el cambio sin esperar al motor, para que la ventana responda al instante.
    pub fn set(&mut self, profile: &str, key: &str, v: &Value) {
        let Some(all) = self.0["profiles"].as_array_mut() else { return };
        for p in all {
            let (this, own) = (p["name"] == profile, p["options"][key]["from"] == "own");
            if this {
                p["options"][key] = json!({ "value": v, "from": "own" });
            } else if profile == GLOBAL && !own {
                p["options"][key] = json!({ "value": v, "from": "global" });
            }
        }
    }
}

/// «Cyberpunk2077.exe» → «Cyberpunk2077».
pub fn stem(exe: &str) -> &str {
    let l = exe.len().saturating_sub(4);
    match exe.get(l..) {
        Some(e) if l > 0 && e.eq_ignore_ascii_case(".exe") => &exe[..l],
        _ => exe,
    }
}

/// El nombre comercial, sin lo que no ayuda a reconocerlo.
pub fn short(name: &str) -> String {
    let name = name.replace("(TM)", "").replace("(R)", "").replace("®", "").replace("™", "");
    let drop = ["NVIDIA", "GeForce", "AMD", "Intel", "Processor", "CPU"];
    let words = name.split_whitespace().take_while(|w| *w != "@");
    words.filter(|w| !drop.contains(w) && !w.ends_with("-Core")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_global_change_reaches_those_who_inherit() {
        let o = |from: &str| json!({ "overlay.scale": { "value": 1.0, "from": from } });
        let mut c = Config(json!({ "profiles": [
            { "name": "Global", "options": o("default") }, { "name": "A", "options": o("default") }, { "name": "B", "options": o("own") },
        ] }));
        c.set(GLOBAL, "overlay.scale", &json!(2.0));
        let v = |c: &Config, p| (c.number(p, "overlay.scale", 0.0), c.own(p, "overlay.scale"));
        assert_eq!((v(&c, GLOBAL), v(&c, "A"), v(&c, "B")), ((2.0, true), (2.0, false), (1.0, true)));
        c.set("A", "overlay.scale", &json!(3.0));
        assert_eq!((v(&c, "A"), v(&c, GLOBAL).0), ((3.0, true), 2.0));
        assert_eq!(c.number("no existe", "x", 7.0), 7.0);
    }

    #[test]
    fn names_are_short() {
        assert_eq!(short("NVIDIA GeForce RTX 5080"), "RTX 5080");
        assert_eq!(short("AMD Ryzen 7 9800X3D 8-Core Processor"), "Ryzen 7 9800X3D");
        assert_eq!(short("AMD Radeon(TM) Graphics"), "Radeon Graphics");
        assert_eq!(short("Intel(R) Core(TM) i5-9400F CPU @ 2.90GHz"), "Core i5-9400F");
        assert_eq!((stem("Juego.EXE"), stem("ñ"), stem(".exe")), ("Juego", "ñ", ".exe"));
    }
}
