//! Lectura de la tabla SMBIOS. Ignora a propósito números de serie y UUID.

#[derive(Debug, PartialEq, Default)]
pub struct Module {
    pub slot: String,
    pub manufacturer: String,
    pub part: String,
    pub bytes: u64,
    pub speed_mts: Option<u16>,
}

#[derive(Debug, PartialEq, Default)]
pub struct Tables {
    pub board: Option<(String, String)>,
    pub modules: Vec<Module>,
}

/// Textos de relleno que muchas BIOS dejan sin cambiar. No dicen nada del equipo.
fn filler(s: &str) -> bool {
    const FILLER: [&str; 10] = [
        "unknown",
        "undefined",
        "not specified",
        "not available",
        "none",
        "n/a",
        "default string",
        "o.e.m.",
        "system manufacturer",
        "system product name",
    ];
    let s = s.to_ascii_lowercase();
    FILLER.contains(&s.as_str()) || s.starts_with("to be filled")
}

/// `raw`: resultado de GetSystemFirmwareTable('RSMB'), con 8 bytes de cabecera.
pub fn parse(raw: &[u8]) -> Tables {
    let mut out = Tables::default();
    let mut t = raw.get(8..).unwrap_or_default();
    while t.len() >= 4 {
        let (kind, len) = (t[0], t[1] as usize);
        if len < 4 || len > t.len() || kind == 127 {
            break;
        }
        let (head, tail) = t.split_at(len);
        // Las cadenas acaban con un doble nulo.
        let Some(end) = tail.windows(2).position(|w| w == [0, 0]) else { break };
        let strings: Vec<_> = tail[..end].split(|b| *b == 0).collect();
        let text = |off: usize| {
            let i = head.get(off).copied().unwrap_or(0) as usize;
            let s = i.checked_sub(1).and_then(|i| strings.get(i));
            s.map(|s| String::from_utf8_lossy(s).trim().to_owned()).filter(|s| !filler(s)).unwrap_or_default()
        };
        let u16_at = |o: usize| head.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let u32_at = |o: usize| head.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        match kind {
            2 if out.board.is_none() => out.board = Some((text(4), text(5))),
            17 => {
                let bytes = match u16_at(0x0C) {
                    None | Some(0) | Some(0xFFFF) => 0,
                    Some(0x7FFF) => (u32_at(0x1C).unwrap_or(0) as u64 & 0x7FFF_FFFF) << 20,
                    Some(v) if v & 0x8000 != 0 => ((v & 0x7FFF) as u64) << 10,
                    Some(v) => (v as u64) << 20,
                };
                if bytes > 0 {
                    let speed = [0x20, 0x15].into_iter().filter_map(u16_at).find(|v| !matches!(v, 0 | 0xFFFF));
                    out.modules.push(Module {
                        slot: text(0x10),
                        manufacturer: text(0x17),
                        part: text(0x1A),
                        bytes,
                        speed_mts: speed,
                    });
                }
            }
            _ => {}
        }
        t = &tail[end + 2..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<u8> {
        let mut v = vec![0u8; 8];
        v.extend([2, 8, 0, 0, 1, 2, 0, 0]);
        v.extend(b"ACME\0Placa X\0\0");
        let mut m = vec![0u8; 0x22];
        (m[0], m[1]) = (17, 0x22);
        m[0x0C..0x0E].copy_from_slice(&0x7FFFu16.to_le_bytes());
        m[0x1C..0x20].copy_from_slice(&32768u32.to_le_bytes());
        m[0x15..0x17].copy_from_slice(&4800u16.to_le_bytes());
        m[0x20..0x22].copy_from_slice(&6000u16.to_le_bytes());
        (m[0x10], m[0x17], m[0x1A]) = (1, 2, 3);
        v.extend(&m);
        v.extend(b"DIMMA2\0RamCo\0PN-1 \0\0");
        let mut empty = m.clone();
        empty[0x0C..0x0E].copy_from_slice(&[0, 0]);
        v.extend(empty);
        v.extend(b"DIMMB1\0\0");
        v.extend([127, 4, 0, 0, 0, 0]);
        v
    }

    #[test]
    fn reads_board_and_modules() {
        let t = parse(&table());
        assert_eq!(t.board, Some(("ACME".into(), "Placa X".into())));
        let m = Module {
            slot: "DIMMA2".into(),
            manufacturer: "RamCo".into(),
            part: "PN-1".into(),
            bytes: 32 << 30,
            speed_mts: Some(6000),
        };
        assert_eq!(t.modules, [m]);
    }

    #[test]
    fn filler_texts_are_left_out() {
        let mut t = vec![0u8; 8];
        t.extend([2, 8, 0, 0, 1, 2, 0, 0]);
        t.extend(b"To Be Filled By O.E.M.\0Default string\0\0");
        assert_eq!(parse(&t).board, Some((String::new(), String::new())));
        for real in ["Unknown Worlds", "ASUSTeK", "04CD"] {
            assert!(!filler(real), "{real}");
        }
    }

    #[test]
    fn malformed_tables_never_panic() {
        let t = table();
        for n in 0..t.len() {
            parse(&t[..n]);
        }
        for i in 8..t.len() {
            for b in [0, 1, 0x7F, 0xFF] {
                let mut x = t.clone();
                x[i] = b;
                parse(&x);
            }
        }
    }
}
