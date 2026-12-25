use std::{fmt, str::FromStr};

const ALT: u32 = 1;
const CTRL: u32 = 2;
const SHIFT: u32 = 4;

/// Combinación validada. Se escribe como `Ctrl+Shift+F9`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Chord {
    modifiers: u32,
    key: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChordError {
    Empty,
    UnknownKey(String),
    NoKey,
    SeveralKeys,
    WindowsKey,
    Reserved(&'static str),
    NeedsModifier,
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "la combinación está vacía"),
            Self::UnknownKey(k) => write!(f, "tecla desconocida: «{k}»"),
            Self::NoKey => write!(f, "falta una tecla además de los modificadores"),
            Self::SeveralKeys => write!(f, "solo puede haber una tecla además de los modificadores"),
            Self::WindowsKey => write!(f, "las combinaciones con la tecla Windows están reservadas al sistema"),
            Self::Reserved(why) => write!(f, "combinación reservada: {why}"),
            Self::NeedsModifier => {
                write!(f, "esa tecla necesita Ctrl o Alt; si no, dejaría de funcionar al escribir o jugar")
            }
        }
    }
}

impl std::error::Error for ChordError {}

/// Nombre, código virtual y si puede usarse sin Ctrl ni Alt.
const NAMED: [(&str, u16, bool); 18] = [
    ("Pause", 0x13, true),
    ("ScrollLock", 0x91, true),
    ("Space", 0x20, false),
    ("PageUp", 0x21, false),
    ("PageDown", 0x22, false),
    ("End", 0x23, false),
    ("Home", 0x24, false),
    ("Left", 0x25, false),
    ("Up", 0x26, false),
    ("Right", 0x27, false),
    ("Down", 0x28, false),
    ("Insert", 0x2D, false),
    ("Delete", 0x2E, false),
    ("Tab", 0x09, false),
    ("NumMultiply", 0x6A, false),
    ("NumAdd", 0x6B, false),
    ("NumSubtract", 0x6D, false),
    ("NumDivide", 0x6F, false),
];

fn key(name: &str) -> Option<(u16, bool)> {
    let n = name.to_ascii_lowercase();
    if let [c @ (b'a'..=b'z' | b'0'..=b'9')] = n.as_bytes() {
        return Some((c.to_ascii_uppercase() as u16, false));
    }
    let number =
        |prefix: &str| n.strip_prefix(prefix).filter(|r| !r.starts_with(['0', '+']) || *r == "0")?.parse::<u16>().ok();
    if let Some(i @ 1..=24) = number("f") {
        return Some((0x6F + i, true));
    }
    if let Some(i @ 0..=9) = number("num") {
        return Some((0x60 + i, false));
    }
    NAMED.iter().find(|k| k.0.eq_ignore_ascii_case(&n)).map(|k| (k.1, k.2))
}

impl FromStr for Chord {
    type Err = ChordError;

    fn from_str(s: &str) -> Result<Self, ChordError> {
        if s.trim().is_empty() {
            return Err(ChordError::Empty);
        }
        let (mut modifiers, mut found) = (0, None);
        for part in s.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers |= CTRL,
                "alt" => modifiers |= ALT,
                "shift" => modifiers |= SHIFT,
                "win" | "windows" | "super" => return Err(ChordError::WindowsKey),
                _ => {
                    let k = key(part).ok_or_else(|| ChordError::UnknownKey(part.into()))?;
                    if found.replace(k).is_some() {
                        return Err(ChordError::SeveralKeys);
                    }
                }
            }
        }
        let (key, alone) = found.ok_or(ChordError::NoKey)?;
        let reserved = match (modifiers, key) {
            (_, 0x7B) => Some("F12 pertenece al depurador de Windows"),
            (m, 0x2E) if m & (CTRL | ALT) == CTRL | ALT => Some("Ctrl+Alt+Supr pertenece a Windows"),
            (m, 0x09) if m & ALT != 0 => Some("Alt+Tab cambia de ventana"),
            (m, 0x73) if m & ALT != 0 => Some("Alt+F4 cierra la ventana"),
            (ALT, 0x20) => Some("Alt+Espacio abre el menú de la ventana"),
            _ => None,
        };
        if let Some(why) = reserved {
            return Err(ChordError::Reserved(why));
        }
        if !alone && modifiers & (CTRL | ALT) == 0 {
            return Err(ChordError::NeedsModifier);
        }
        Ok(Self { modifiers, key })
    }
}

impl Chord {
    /// Valores para RegisterHotKey, sin MOD_NOREPEAT.
    pub fn codes(self) -> (u32, u32) {
        (self.modifiers, self.key as u32)
    }

    pub fn is_alt_gr(self) -> bool {
        self.modifiers & (CTRL | ALT) == CTRL | ALT
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (bit, name) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
            if self.modifiers & bit != 0 {
                f.write_str(name)?;
            }
        }
        match self.key {
            k @ 0x70..=0x87 => write!(f, "F{}", k - 0x6F),
            k @ 0x60..=0x69 => write!(f, "Num{}", k - 0x60),
            k => match NAMED.iter().find(|n| n.1 == k) {
                Some(n) => f.write_str(n.0),
                None => write!(f, "{}", k as u8 as char),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<Chord, ChordError> {
        s.parse()
    }

    #[test]
    fn valid_chords_round_trip() {
        for s in
            ["Ctrl+Shift+F9", "Alt+Z", "F24", "Pause", "Ctrl+Alt+Num0", "Ctrl+PageUp", "Ctrl+Alt+Shift+0", "Shift+F1"]
        {
            let c = p(s).unwrap();
            assert_eq!(c.to_string(), s);
            assert_eq!(p(&c.to_string()), Ok(c));
        }
        assert_eq!(p(" shift + CONTROL + f9 "), p("Ctrl+Shift+F9"));
        assert_eq!(p("Ctrl+Shift+F9").unwrap().codes(), (6, 0x78));
    }

    #[test]
    fn invalid_chords_explain_why() {
        use ChordError::*;
        for (s, e) in [
            ("", Empty),
            ("Ctrl+Shift", NoKey),
            ("Ctrl+A+B", SeveralKeys),
            ("Win+F1", WindowsKey),
            ("A", NeedsModifier),
            ("Shift+A", NeedsModifier),
            ("Space", NeedsModifier),
            ("Ctrl+F25", UnknownKey("F25".into())),
            ("Ctrl+F0", UnknownKey("F0".into())),
            ("Ctrl+F09", UnknownKey("F09".into())),
            ("Ctrl+Num10", UnknownKey("Num10".into())),
            ("Ctrl+ñ", UnknownKey("ñ".into())),
            ("Ctrl++", UnknownKey("".into())),
        ] {
            assert_eq!(p(s), Err(e), "{s}");
        }
        for s in ["F12", "Ctrl+Shift+F12", "Ctrl+Alt+Delete", "Alt+Tab", "Alt+Shift+Tab", "Alt+F4", "Alt+Space"] {
            assert!(matches!(p(s), Err(Reserved(_))), "{s}");
        }
    }
}
