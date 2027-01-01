//! Lo que pide permiso de administrador, una sola vez y solo si el usuario lo pulsa.

use framelay_setup::{Fps, elevated, fps, grant_fps, install_sensors, my_sid, remove_sensors, sensors_outcome, tell};
use std::path::PathBuf;

/// El auxiliar que viene con el programa, si viene.
pub fn bundled() -> Option<PathBuf> {
    let d = std::env::current_exe().ok()?.with_file_name("sensors");
    d.join("framelay-sensors.exe").is_file().then_some(d)
}

/// La orden de la ventana: abre el aviso de Windows y cuenta cómo ha ido.
pub fn ask(what: &[String], window: isize) -> Result<(), String> {
    let run = |args: &[&str], failed: &str| match elevated(args, window)? {
        0 => Ok(()),
        _ => Err(sensors_outcome().filter(|_| args[0] != "fps").unwrap_or_else(|| failed.into())),
    };
    let what: Vec<&str> = what.iter().map(String::as_str).collect();
    let said = match what[..] {
        ["fps"] if fps() == Fps::Ok => "Ya está activado",
        ["fps"] => {
            let me = my_sid().ok_or("Windows no dice qué usuario eres")?;
            run(&["setup-apply", "fps", &me], "Windows no ha dejado dar el permiso")?;
            "Listo. Cierra sesión en Windows y vuelve a entrar para ver los FPS"
        }
        ["sensors"] => {
            bundled().ok_or("Esta copia no trae el lector de temperatura")?;
            run(&["setup-apply", "sensors"], "No se ha podido activar")?;
            "Listo. La temperatura aparecerá en menos de un minuto"
        }
        ["sensors", "off"] => {
            run(&["setup-apply", "sensors", "off"], "No se ha podido quitar")?;
            "Lector de temperatura quitado"
        }
        // Lo que se ha escrito en la ventana, al pulsar «Enviar».
        ["mail", letter] => {
            tell(letter)?;
            "Enviado. ¡Gracias!"
        }
        _ => return Err("usa «setup fps», «setup sensors» o «setup sensors off»".into()),
    };
    println!("{said}");
    Ok(())
}

/// Ya con permisos. Solo hace estas tres cosas.
pub fn apply(what: &[String]) -> Result<(), String> {
    let what: Vec<&str> = what.iter().map(String::as_str).collect();
    match what[..] {
        ["fps", user] => grant_fps(user),
        ["sensors"] => install_sensors(&bundled().ok_or("falta el auxiliar")?),
        ["sensors", "off"] => remove_sensors(),
        _ => Err("orden desconocida".into()),
    }
}
