//! Órdenes que no necesitan el motor: perfiles, configuración y aplicación activa.

use framelay_config::{
    Config, GLOBAL, Origin, TEMPLATE, add_profile, origin, remove_profile, save, set_option, unset_option,
};
use framelay_process::{App, Desktop, Key, Rule, Seen, System, Tracker};
use std::path::Path;

/// `None` si la orden no es de este módulo.
pub fn command(name: &str, args: &[String], pid: Option<u32>, file: &Path) -> Option<Result<(), String>> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = match (name, args.as_slice()) {
        ("app", _) => app(file, pid),
        ("config", []) => check(file),
        ("config", ["init"]) if file.exists() => Err(format!("ya existe {}", file.display())),
        ("config", ["init"]) => {
            save(file, TEMPLATE).map_err(|e| e.to_string()).map(|_| println!("Creado {}", file.display()))
        }
        ("profiles", []) => list(file),
        ("profiles", ["add", n, exe]) => edit(file, |t| add_profile(t, n, exe).map_err(|e| e.to_string())),
        ("profiles", ["add", n]) => crate::client::active_exe()
            .and_then(|exe| edit(file, |t| add_profile(t, n, &exe).map_err(|e| e.to_string()))),
        ("profiles", ["show", n]) => show(file, n),
        ("profiles", ["set", n, k, v]) => edit(file, |t| set_option(t, n, k, v).map_err(|e| e.to_string())),
        ("profiles", ["unset", n, k]) => edit(file, |t| unset_option(t, n, k).map_err(|e| e.to_string())),
        ("profiles", ["remove", n]) => edit(file, |t| remove_profile(t, n).map_err(|e| e.to_string())),
        ("profiles" | "config", _) => Err("argumentos no válidos; ejecuta «framelay-cli» para ver la ayuda".into()),
        _ => return None,
    };
    Some(r)
}

fn read(file: &Path) -> Result<String, String> {
    framelay_config::read(file).map_err(|e| e.to_string())
}

fn load(file: &Path) -> Result<Config, String> {
    Config::parse(&read(file)?).map_err(|e| format!("{}:\n{e}", file.display()))
}

fn check(file: &Path) -> Result<(), String> {
    let c = load(file)?;
    let origin = if file.exists() { "correcto" } else { "no existe; se usan los valores predeterminados" };
    println!("{}: {origin}\nPerfiles: {}", file.display(), c.profiles.len());
    Ok(())
}

fn list(file: &Path) -> Result<(), String> {
    let c = load(file)?;
    println!("{GLOBAL}  (para todo lo que no tenga perfil)");
    c.profiles.iter().for_each(|p| println!("{}  {}", p.name, p.matches.join(", ")));
    Ok(())
}

/// Lo que se aplicará con ese perfil y de dónde sale cada valor.
fn show(file: &Path, name: &str) -> Result<(), String> {
    let (text, c) = (read(file)?, load(file)?);
    let p = c.profiles.iter().find(|p| p.name.to_lowercase() == name.to_lowercase());
    if p.is_none() && !name.eq_ignore_ascii_case(GLOBAL) {
        return Err(format!("no existe el perfil «{name}»"));
    }
    let e = c.effective(p);
    println!("{}", e.name);
    if let Some(p) = p {
        println!(
            "Ejecutables: {}",
            if p.matches.is_empty() { "ninguno; solo a mano".into() } else { p.matches.join(", ") }
        );
        if let Some(g) = p.game {
            println!("Tratar como juego: {}", if g { "sí" } else { "no" });
        }
    }
    println!();
    for (k, v) in e.options() {
        let from = match (origin(&text, &e.name, &k).map_err(|e| e.to_string())?, p) {
            (Origin::Default, _) => "predeterminado",
            (_, None) => "",
            (Origin::Own, _) => "propio",
            (Origin::Global, _) => "del global",
        };
        for (i, l) in v.lines().enumerate() {
            let (k, from) = if i == 0 { (k.as_str(), from) } else { ("", "") };
            println!("  {k:<34} {from:<15} {l}");
        }
    }
    Ok(())
}

fn edit(file: &Path, f: impl Fn(&str) -> Result<String, String>) -> Result<(), String> {
    save(file, &f(&read(file)?)?).map_err(|e| e.to_string())?;
    println!("Guardado en {}", file.display());
    Ok(())
}

/// El escritorio, con la aplicación activa ya decidida.
struct Fixed(Desktop, Seen);

impl System for Fixed {
    fn foreground(&mut self) -> Option<Seen> {
        Some(self.1.clone())
    }
    fn alive(&mut self, key: Key) -> bool {
        self.0.alive(key)
    }
    fn listed_game(&mut self, path: &str) -> bool {
        self.0.listed_game(path)
    }
}

fn app(file: &Path, pid: Option<u32>) -> Result<(), String> {
    let c = load(file)?;
    let mut d = Desktop::default();
    let Some(s) = pid.map_or_else(|| d.foreground(), Desktop::describe) else {
        return Err("no hay ninguna aplicación que se pueda consultar".into());
    };
    let find = |a: &App| c.find(&a.exe, a.path.as_deref());
    let rule = |a: &App| Rule { has_profile: find(a).is_some(), game: find(a).and_then(|p| p.game) };
    let game = Tracker::default().update(&mut Fixed(d, s.clone()), rule).and_then(|a| a.game);
    println!("Ejecutable: {}  (PID {})", s.app.exe, s.app.key.pid);
    println!("Ruta: {}", s.app.path.as_deref().unwrap_or("Windows no permite consultarla"));
    if pid.is_none() {
        let mode = match (s.exclusive, s.fullscreen) {
            (true, _) => "exclusiva",
            (_, true) => "sin bordes",
            _ => "no",
        };
        println!("Pantalla completa: {mode}");
    }
    println!("Juego: {}", game.map_or("no".into(), |g| format!("sí ({g:?})")));
    println!("Perfil: {}", find(&s.app).map_or(GLOBAL, |p| &p.name));
    Ok(())
}
