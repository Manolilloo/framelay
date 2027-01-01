//! La ventana del programa. Solo conoce la API del motor: si se cierra, el overlay sigue.
#![windows_subsystem = "windows"]

mod app;
mod canvas;
mod chord;
mod config;
mod data;
mod draft;
mod editor;
mod gallery;
mod home;
mod inspect;
mod link;
mod lists;
mod mail;
mod scene;
mod support;
mod tray;
mod ui;
mod window;

use std::{io, os::windows::process::CommandExt, process::Command};

/// Vuelve a abrir este mismo programa.
pub fn open_self(args: &[&str]) -> io::Result<()> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new(std::env::current_exe()?).args(args).creation_flags(CREATE_NO_WINDOW).spawn().map(drop)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let r = if has("--tray") || has("--background") {
        if has("--background") {
            link::background();
        }
        tray::run()
    } else {
        window::run(window::Options {
            software: has("--software"),
            launch: has("--launch"),
            // Para probarla sin quitar el foco a nadie: en otro monitor y sin abrir el motor.
            test: args.iter().position(|a| a == "--test").and_then(|i| args.get(i + 1)?.parse().ok()),
        })
    };
    if r.is_err() {
        std::process::exit(1);
    }
}
