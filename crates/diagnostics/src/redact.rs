//! Quita datos personales de los textos antes de guardarlos.

use serde_json::Value;

pub struct Redactor {
    /// Texto y su sustituto, del más largo al más corto.
    words: Vec<(String, &'static str)>,
}

impl Redactor {
    /// Usuario y equipo actuales.
    pub fn current() -> Self {
        let var = |n: &str| std::env::var(n).unwrap_or_default();
        let folder = var("USERPROFILE").rsplit(['\\', '/']).next().unwrap_or_default().to_owned();
        Self::new(&[(&var("USERNAME"), "<usuario>"), (&folder, "<usuario>"), (&var("COMPUTERNAME"), "<equipo>")])
    }

    pub fn new(words: &[(&str, &'static str)]) -> Self {
        // Con dos letras se estropearían textos normales sin proteger nada.
        let mut words: Vec<_> =
            words.iter().filter(|w| w.0.chars().count() >= 3).map(|w| (w.0.to_owned(), w.1)).collect();
        words.sort_by_key(|w| std::cmp::Reverse(w.0.len()));
        Self { words }
    }

    pub fn text(&self, s: &str) -> String {
        let mut s = hide_user_folders(s);
        for (w, by) in &self.words {
            s = replace_word(&s, w, by);
        }
        s
    }

    /// Todos los textos de un valor. Los nombres de los campos son nuestros y no cambian.
    pub fn value(&self, v: &mut Value) {
        match v {
            Value::String(s) => *s = self.text(s),
            Value::Array(a) => a.iter_mut().for_each(|v| self.value(v)),
            Value::Object(o) => o.values_mut().for_each(|v| self.value(v)),
            _ => {}
        }
    }
}

fn find(s: &str, from: usize, word: &str) -> Option<usize> {
    let (h, w) = (s.as_bytes(), word.as_bytes());
    (from..(h.len() + 1).saturating_sub(w.len()))
        .find(|i| s.is_char_boundary(*i) && h[*i..*i + w.len()].eq_ignore_ascii_case(w))
}

/// Carpeta de cualquier usuario, también con barras normales.
fn hide_user_folders(s: &str) -> String {
    let (mut out, mut at) = (String::new(), 0);
    let next = |from| [r"\users\", "/users/"].iter().filter_map(|p| find(s, from, p)).min();
    while let Some(i) = next(at) {
        let name = i + r"\users\".len();
        out.push_str(&s[at..name]);
        at = s[name..].find(['\\', '/', '"', '\'']).map_or(s.len(), |n| name + n);
        out.push_str("<usuario>");
    }
    out + &s[at..]
}

fn replace_word(s: &str, word: &str, by: &str) -> String {
    let (mut out, mut at) = (String::new(), 0);
    while let Some(i) = find(s, at, word) {
        let end = i + word.len();
        let inside = s[..i].chars().next_back().is_some_and(char::is_alphanumeric)
            || s[end..].chars().next().is_some_and(char::is_alphanumeric);
        out.push_str(&s[at..i]);
        out.push_str(if inside { &s[i..end] } else { by });
        at = end;
    }
    out + &s[at..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_data_is_removed_and_the_rest_survives() {
        let r = Redactor::new(&[("ana", "<usuario>"), ("PC-ÑU", "<equipo>"), ("ab", "<usuario>")]);
        for (from, to) in [
            (r"C:\Users\Ana\x\juego.exe", r"C:\Users\<usuario>\x\juego.exe"),
            (r"c:\users\Otra Persona\a", r"c:\users\<usuario>\a"),
            ("C:/Users/otra", "C:/Users/<usuario>"),
            ("Error de ANA: falla", "Error de <usuario>: falla"),
            ("ventana banana analiza", "ventana banana analiza"),
            ("equipo PC-ÑU, ab", "equipo <equipo>, ab"),
            ("ñañaña €", "ñañaña €"),
            ("", ""),
        ] {
            assert_eq!(r.text(from), to);
        }
        let mut v = serde_json::json!({ "ana": ["ana", 1, { "x": r"D:\Users\q" }] });
        r.value(&mut v);
        assert_eq!(v, serde_json::json!({ "ana": ["<usuario>", 1, { "x": r"D:\Users\<usuario>" }] }));
    }
}
