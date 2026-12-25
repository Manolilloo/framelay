//! Nombre de una tecla como lo entiende el motor: él decide después si la combinación vale.

const NAMED: [(u16, &str); 18] = [
    (0x13, "Pause"),
    (0x91, "ScrollLock"),
    (0x20, "Space"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x09, "Tab"),
    (0x6A, "NumMultiply"),
    (0x6B, "NumAdd"),
    (0x6D, "NumSubtract"),
    (0x6F, "NumDivide"),
];

#[derive(Debug, PartialEq)]
pub enum Pressed {
    /// Solo un modificador: se espera al resto.
    Waiting,
    Cancel,
    Clear,
    Chord(String),
    Unknown,
}

pub fn pressed(key: u16, ctrl: bool, alt: bool, shift: bool) -> Pressed {
    let name = match key {
        0x10 | 0x11 | 0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5 => return Pressed::Waiting,
        0x1B => return Pressed::Cancel,
        0x2E | 0x08 if !ctrl && !alt && !shift => return Pressed::Clear,
        0x70..=0x87 => format!("F{}", key - 0x6F),
        0x60..=0x69 => format!("Num{}", key - 0x60),
        0x30..=0x39 | 0x41..=0x5A => (key as u8 as char).to_string(),
        k => match NAMED.iter().find(|n| n.0 == k) {
            Some(n) => n.1.into(),
            None => return Pressed::Unknown,
        },
    };
    let part = |on, s| if on { s } else { "" };
    Pressed::Chord(format!("{}{}{}{name}", part(ctrl, "Ctrl+"), part(alt, "Alt+"), part(shift, "Shift+")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_are_written_like_in_the_file() {
        assert_eq!(pressed(0x78, true, false, true), Pressed::Chord("Ctrl+Shift+F9".into()));
        assert_eq!(pressed(0x4B, false, true, false), Pressed::Chord("Alt+K".into()));
        assert_eq!(pressed(0x2E, false, false, false), Pressed::Clear);
        assert_eq!(pressed(0x2E, true, false, false), Pressed::Chord("Ctrl+Delete".into()));
        assert_eq!(
            (pressed(0x11, true, false, false), pressed(0x1B, false, false, false)),
            (Pressed::Waiting, Pressed::Cancel)
        );
        assert_eq!(pressed(0xFF, false, false, false), Pressed::Unknown);
    }
}
