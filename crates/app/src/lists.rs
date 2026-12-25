//! Juegos y ajustes: listas sobre una columna centrada que se desplaza.

use crate::{app::App, canvas::*, config::*, link::Engine, ui::*};
use serde_json::{Value, json};

const WIDTH: f32 = 760.0;
const ROW: f32 = 68.0;

/// Las acciones con tecla, con palabras de la interfaz.
const KEYS: [(&str, &str); 8] = [
    ("toggle_overlay", "Mostrar u ocultar el overlay"),
    ("next_page", "Pasar de página"),
    ("toggle_graphs", "Ritmo de fotogramas"),
    ("next_profile", "Cambiar de perfil"),
    ("show_overlay", "Mostrar el overlay"),
    ("hide_overlay", "Ocultar el overlay"),
    ("toggle_extra_monitoring", "Medir también lo que no se ve"),
    ("restart_presentation", "Volver a colocar el overlay"),
];

impl App {
    /// Columna desplazable. `f` dibuja desde la altura que recibe y devuelve dónde acaba.
    fn column(&mut self, ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Self, &mut Ui, f32, f32, f32) -> f32) {
        let w = WIDTH.min(r.w - 88.0);
        let scroll = self.scroll;
        let end = ui.c.clipped(r, |c| {
            let mut inner = Ui {
                c,
                hits: std::mem::take(&mut ui.hits),
                hover: ui.hover.clone(),
                down: ui.down.clone(),
                focus: ui.focus.clone(),
            };
            let end = f(self, &mut inner, r.x + 44.0, r.y + 16.0 - scroll, w);
            ui.hits = inner.hits;
            end
        });
        self.overflow = end + scroll + 48.0 - r.bottom();
        self.scroll = scroll.min(self.overflow.max(0.0));
    }

    pub fn games(&mut self, ui: &mut Ui, r: Rect) {
        self.column(ui, r, |a, ui, x, mut y, w| {
            let active = a.game().map(str::to_owned);
            let matches = |p: &Value, exe: &str| {
                let list = p["match"].as_array().into_iter().flatten().filter_map(Value::as_str);
                list.into_iter().any(|m| m.eq_ignore_ascii_case(exe))
            };
            let profiles: Vec<Value> = a.config.profiles().filter(|p| p["name"] != GLOBAL).cloned().collect();
            let pending = active.filter(|e| !profiles.iter().any(|p| matches(p, e)));
            let mut bx = x;
            if let Some(e) = &pending {
                let label = ui.c.cut(&format!("Crear perfil para {}", stem(e)), 15.0, 450, w * 0.6);
                bx += ui.button(bx, y, &label, true, Act::CreateActive) + 8.0;
            }
            ui.button(bx, y, "Elegir un juego…", pending.is_none(), Act::ChooseGame);
            y += CHIP + 24.0;
            if profiles.is_empty() {
                let t = "Todavía no hay ninguno. Todos los juegos usan el overlay general, sin tener que añadirlos. \
                         Crea un perfil solo si quieres que uno se vea distinto.";
                return y + ui.c.paragraph((x, y, w.min(560.0)), t, 17.0, 400, SOFT);
            }
            for p in &profiles {
                let name = p["name"].as_str().unwrap_or_default().to_owned();
                ui.c.fill(Rect::new(x, y, w, 1.0), 0.0, EDGE);
                let middle = y + ROW / 2.0;
                let mut right = x + w;
                ui.switch(right, middle, a.config.get(&name, "visible") != &json!(false), Act::Visible(name.clone()));
                right -= 60.0;
                let remove = Act::Remove(name.clone());
                let sure = a.confirm.as_ref() == Some(&remove);
                for (label, on, act) in [
                    (if sure { "¿Seguro? Quitar" } else { "Quitar" }, sure, remove),
                    ("Cambiar overlay", false, Act::Customize(name.clone())),
                ] {
                    let bw = ui.c.width(label, 15.0, 450) + 30.0;
                    right -= bw + 8.0;
                    ui.button(right, middle - CHIP / 2.0, label, on, act);
                }
                let exes: Vec<&str> =
                    p["match"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let live = a.game().is_some_and(|e| matches(p, e));
                let title = ui.c.cut(&name, 17.0, 500, right - x - 16.0);
                ui.text(x, middle - 4.0, &title, 17.0, 500, INK);
                let state = if live { "abierto ahora, " } else { "" };
                let sub = ui.c.cut(&format!("{state}{}", exes.join(", ")), 14.0, 400, right - x - 16.0);
                ui.text(x, middle + 17.0, &sub, 14.0, 400, if live { ACCENT } else { SOFT });
                y += ROW;
            }
            ui.c.fill(Rect::new(x, y, w, 1.0), 0.0, EDGE);
            let t = "El interruptor decide si el overlay sale en ese juego. Quitar un perfil no borra el juego: vuelve a usar el overlay general.";
            y + 18.0 + ui.c.paragraph((x, y + 18.0, w.min(620.0)), t, 15.0, 400, SOFT)
        });
    }

    pub fn settings(&mut self, ui: &mut Ui, r: Rect) {
        self.column(ui, r, |a, ui, x, y, w| {
            let y = a.hotkeys(ui, x, y, w);
            let y = a.speed(ui, x, y, w);
            let y = a.sources(ui, x, y, w);
            a.engine_box(ui, x, y, w)
        });
    }

    fn hotkeys(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        ui.heading(x, y, "Teclas");
        y += 24.0;
        let t = "Funcionan dentro del juego. Pulsa una para cambiarla: Esc la deja como estaba y Supr la quita.";
        y += ui.c.paragraph((x, y, w), t, 15.0, 400, SOFT) + 12.0;
        for (id, label) in KEYS {
            let middle = y + 23.0;
            ui.c.fill(Rect::new(x, y, w, 1.0), 0.0, EDGE);
            ui.text(x, middle + 5.0, label, 15.0, 400, INK);
            let waiting = self.capture.as_deref() == Some(id);
            let chord = self.config.get(GLOBAL, &format!("hotkeys.{id}")).as_str().unwrap_or_default().to_owned();
            let text = match (waiting, chord.as_str()) {
                (true, _) => "Pulsa la combinación…",
                (_, "") => "Sin tecla",
                (_, c) => c,
            };
            let bw = ui.c.width(text, 15.0, 450) + 30.0;
            ui.button(x + w - bw, middle - CHIP / 2.0, text, waiting, Act::Hotkey(id.into()));
            let all = self.state["hotkeys"].as_array();
            let problem = all.and_then(|h| h.iter().find(|h| h["action"] == id)?["problem"].as_str());
            if let Some(p) = problem {
                let room = w - bw - ui.c.width(label, 15.0, 400) - 40.0;
                let p = ui.c.cut(p, 14.0, 400, room);
                ui.right(x + w - bw - 14.0, middle + 5.0, &p, 14.0, 400, ACCENT);
            }
            y += 46.0;
        }
        y + 34.0
    }

    fn speed(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        ui.heading(x, y, "Cada cuánto se mide");
        y += 24.0;
        let t = "En automático cada sensor va a su ritmo recomendado. Más rápido gasta algo más de procesador.";
        y += ui.c.paragraph((x, y, w), t, 15.0, 400, SOFT) + 12.0;
        let now = self.config.get(GLOBAL, "refresh_ms").as_u64();
        let mut items = vec![("Automático".to_owned(), now.is_none(), Act::Refresh(None))];
        for ms in self.config.0["choices"]["refresh_ms"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            let label = format!("{} s", ms as f64 / 1000.0).replace('.', ",");
            items.push((label, now == Some(ms), Act::Refresh(Some(ms))));
        }
        y + ui.chips((x, y), w, items) + 38.0
    }

    fn sources(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        let Some(list) = self.providers.as_array().cloned() else { return y };
        ui.heading(x, y, "De dónde salen los datos");
        y += 24.0;
        let t = "Se eligen solas según tu equipo. Apaga una solo si da problemas.";
        y += ui.c.paragraph((x, y, w), t, 15.0, 400, SOFT) + 12.0;
        let off = self.config.get(GLOBAL, "disabled_sources").as_array().cloned().unwrap_or_default();
        for p in &list {
            let id = p["id"].as_str().unwrap_or_default();
            let on = !off.iter().any(|o| o == id);
            let middle = y + 23.0;
            ui.c.fill(Rect::new(x, y, w, 1.0), 0.0, EDGE);
            let name = ui.text(x, middle + 5.0, &source_name(id), 15.0, 400, if on { INK } else { SOFT });
            ui.switch(x + w, middle, on, Act::Source(id.into()));
            let text = if on { state_text(p) } else { "apagada".into() };
            let text = ui.c.cut(&text, 14.0, 400, w - name - 90.0);
            ui.right(x + w - 60.0, middle + 5.0, &text, 14.0, 400, SOFT);
            y += 46.0;
        }
        y + 34.0
    }

    fn engine_box(&mut self, ui: &mut Ui, x: f32, mut y: f32, w: f32) -> f32 {
        ui.heading(x, y, "El programa");
        y += 24.0;
        let t = "Al cerrar esta ventana el overlay sigue funcionando. Lo tienes junto al reloj para volver aquí o cerrarlo del todo.";
        y += ui.c.paragraph((x, y, w), t, 15.0, 400, SOFT) + 14.0;
        let error =
            self.state["config_error"].as_str().map(|e| format!("El archivo de configuración tiene un error: {e}"));
        let warnings = self.state["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str);
        for p in error.into_iter().chain(warnings.map(str::to_owned)).collect::<Vec<_>>() {
            y += ui.c.paragraph((x, y, w), &p, 15.0, 400, ACCENT) + 8.0;
        }
        let sure = self.confirm == Some(Act::Quit);
        let mut items = vec![];
        if self.engine == Engine::On {
            items.push(("Guardar un informe…".to_owned(), false, Act::Report));
            items.push((if sure { "¿Seguro? Cerrar todo" } else { "Cerrar todo" }.into(), sure, Act::Quit));
        } else {
            items.push(("Abrir el motor".into(), true, Act::Launch));
        }
        y + ui.chips((x, y), w, items)
    }
}

/// «windows-gpu-counters» → «Windows GPU contadores».
fn source_name(id: &str) -> String {
    let words = id.split('-').map(|w| match w {
        "windows" => "Windows".into(),
        "system" => "memoria".into(),
        "storage" => "discos".into(),
        "network" => "red".into(),
        "counters" => "contadores".into(),
        "amd" | "nvidia" | "cpu" | "gpu" | "nvml" | "adlx" | "igcl" => w.to_uppercase(),
        "intel" => "Intel".into(),
        _ => w.to_owned(),
    });
    let name = words.collect::<Vec<_>>().join(" ");
    let mut c = name.chars();
    c.next().map_or(String::new(), |first| first.to_uppercase().chain(c).collect())
}

/// Estado de una fuente, con su motivo si lo hay.
fn state_text(p: &Value) -> String {
    let (name, why) = (p["state"].as_str().unwrap_or_default(), p["reason"].as_str().unwrap_or_default());
    let text = match name {
        "active" => return format!("{} datos", p["sensors"]),
        // No es un fallo: se puede vivir sin ella.
        "recovering" | "not_compatible" if p["optional"].is_string() => {
            return format!("opcional, no está en marcha: {}", p["optional"].as_str().unwrap_or_default());
        }
        "not_started" => "en espera",
        "detecting" => "buscando…",
        "degraded" => "con fallos",
        "recovering" => "recuperándose",
        "not_compatible" => "no hace falta en este equipo",
        "unresponsive" => "no responde",
        "stopped" => "parada",
        "disabled" => "apagada",
        _ => name,
    };
    if why.is_empty() || name == "not_compatible" { text.into() } else { format!("{text}: {why}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_explain_themselves() {
        assert_eq!(source_name("windows-gpu-nueva"), "Windows GPU nueva");
        assert_eq!(state_text(&json!({ "state": "active", "sensors": 48 })), "48 datos");
        assert_eq!(state_text(&json!({ "state": "degraded", "reason": "sin respuesta" })), "con fallos: sin respuesta");
        assert_eq!(
            state_text(&json!({ "state": "not_compatible", "reason": "no hay GPU AMD" })),
            "no hace falta en este equipo"
        );
        let extra = json!({ "state": "recovering", "reason": "no responde", "optional": "temperatura" });
        assert_eq!(state_text(&extra), "opcional, no está en marcha: temperatura");
    }
}
