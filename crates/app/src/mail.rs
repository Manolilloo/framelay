//! Avisar de un fallo o contar una idea a quien hace el programa. La ventana no se conecta a nada: lo lleva el motor.

use crate::{app::App, canvas::*, inspect::Entry, ui::*};
use serde_json::json;

const LINE: f32 = 22.0;
const LINES: usize = 7;

#[derive(Default)]
pub struct Mail {
    pub idea: bool,
    pub text: String,
    pub name: String,
    pub sending: bool,
}

/// Parte en líneas sin cortar palabras, salvo las que no caben enteras. Cada línea, con la letra en la que empieza.
fn lines(s: &str, max: f32, mut width: impl FnMut(&str) -> f32) -> Vec<(usize, String)> {
    let mut out = vec![];
    let mut at = 0;
    for part in s.split('\n') {
        let (mut from, mut line) = (at, String::new());
        for word in part.split_inclusive(' ') {
            if !line.is_empty() && width(&format!("{line}{}", word.trim_end())) > max {
                let n = line.chars().count();
                out.push((from, std::mem::take(&mut line)));
                from += n;
            }
            if width(word.trim_end()) <= max {
                line.push_str(word);
                continue;
            }
            for c in word.chars() {
                line.push(c);
                if width(&line) > max {
                    line.pop();
                    let n = line.chars().count();
                    out.push((from, std::mem::replace(&mut line, c.to_string())));
                    from += n;
                }
            }
        }
        out.push((from, line));
        at += part.chars().count() + 1;
    }
    out
}

impl App {
    pub fn mail(&mut self, ui: &mut Ui, r: Rect) {
        self.column(ui, r, |a, ui, x, mut y, w| {
            let w = w.min(620.0);
            let t = if a.mail.idea {
                "¿Qué le falta a Framelay? Cuéntalo como te salga."
            } else {
                "Cuenta qué hacías y qué ha pasado. Se intenta arreglar en la próxima versión."
            };
            y += ui.c.paragraph((x, y, w), t, 17.0, 400, SOFT) + 18.0;
            ui.segments(
                x,
                y,
                vec![("Un fallo", !a.mail.idea, Act::Idea(false)), ("Una idea", a.mail.idea, Act::Idea(true))],
            );
            y += CHIP + 16.0;
            let e = a.editor.entry.clone();
            y = sheet(ui, (x, y, w), e.as_ref(), Field::Message, &a.mail.text, "Tu mensaje", LINES) + 12.0;
            y = sheet(ui, (x, y, w), e.as_ref(), Field::Who, &a.mail.name, "Tu nombre, si quieres", 1) + 14.0;
            let t =
                "Se envía lo que has escrito, la versión de Framelay y «Windows». Nada de tu equipo ni de tus juegos.";
            y += ui.c.paragraph((x, y, w), t, 14.0, 400, SOFT) + 18.0;
            let label = if a.mail.sending { "Enviando…" } else { "Enviar" };
            ui.button(x, y, label, !a.mail.sending, Act::Send);
            y + CHIP
        });
    }

    /// Lo que hay que llevar al buzón, o nada si aún no se puede.
    pub fn letter(&mut self) -> Option<Vec<String>> {
        if self.mail.sending {
            return None;
        }
        if self.mail.text.trim().chars().count() < 4 {
            self.say("Escribe antes qué ha pasado");
            return None;
        }
        self.mail.sending = true;
        let m = &self.mail;
        let letter = json!({ "kind": if m.idea { "idea" } else { "fallo" }, "text": m.text, "name": m.name });
        Some(vec!["setup".into(), "mail".into(), letter.to_string()])
    }
}

/// Campo de una o varias líneas. Devuelve dónde acaba.
fn sheet(ui: &mut Ui, at: (f32, f32, f32), e: Option<&Entry>, field: Field, text: &str, hint: &str, n: usize) -> f32 {
    let r = Rect::new(at.0, at.1, at.2, n as f32 * LINE + 18.0);
    let t = ui.tap(r, 12.0, Act::Type(field));
    ui.c.fill(r, 12.0, if t.hover { FILL.fade(1.6) } else { FILL });
    let e = e.filter(|e| e.field == field);
    if e.is_some() {
        ui.c.stroke(r, 12.0, 1.5, INK);
    }
    let text = e.map_or(text, |e| &e.text);
    let all = lines(text, r.w - 30.0, |s| ui.c.width(s, 15.0, 450));
    let caret = e.map(|e| e.at());
    let row = caret.map_or(0, |c| all.iter().rposition(|l| l.0 <= c).unwrap_or(0));
    let first = (row + 1).saturating_sub(n);
    ui.inside(r.inset(4.0), |ui| {
        let (x, y) = (r.x + 14.0, r.y + 9.0);
        if text.is_empty() {
            ui.text(x, y + 16.0, hint, 15.0, 450, SOFT.fade(0.8));
        }
        for (i, (from, line)) in all.iter().enumerate().skip(first).take(n) {
            let y = y + (i - first) as f32 * LINE;
            if e.is_some_and(Entry::marked) && !line.is_empty() {
                let w = ui.c.width(line, 15.0, 450);
                ui.c.fill(Rect::new(x - 2.0, y, w + 4.0, LINE - 1.0), 3.0, INK.fade(0.25));
            }
            ui.text(x, y + 16.0, line, 15.0, 450, INK);
            if let Some(c) = caret.filter(|_| i == row && !e.is_some_and(Entry::marked)) {
                let before: String = line.chars().take(c - from).collect();
                // El espacio del final no cuenta al medir.
                let w = ui.c.width(&format!("{before}|"), 15.0, 450) - ui.c.width("|", 15.0, 450);
                ui.c.fill(Rect::new(x + w, y + 1.0, 1.5, 19.0), 0.0, INK);
            }
        }
    });
    r.bottom()
}

#[cfg(test)]
mod tests {
    use super::lines;

    #[test]
    fn words_stay_whole_and_no_letter_is_lost() {
        let cut = |s: &str| lines(s, 10.0, |s| s.chars().count() as f32);
        assert_eq!(cut(""), [(0, String::new())]);
        assert_eq!(cut("uno dos tres"), [(0, "uno dos ".into()), (8, "tres".into())]);
        assert_eq!(cut("a\n\nñu"), [(0, "a".into()), (2, String::new()), (3, "ñu".into())]);
        for s in ["abcdefghijklmnopqrstuvwxyz", "a abcdefghijklmnop b c", "  hola   qué    tal estás  "] {
            let l = cut(s);
            assert_eq!(l.iter().map(|l| l.1.as_str()).collect::<String>(), s);
            assert!(l.iter().all(|l| l.1.trim_end().chars().count() <= 10));
            assert!(l.windows(2).all(|p| p[0].0 + p[0].1.chars().count() == p[1].0));
        }
    }
}
