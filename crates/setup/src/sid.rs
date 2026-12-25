//! Identificadores de usuarios y grupos de Windows.

use crate::wide;
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree},
    Security::{
        Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW},
        GetTokenInformation, LookupAccountSidW, PSID, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

pub struct Sid(pub PSID);

impl Sid {
    pub fn parse(s: &str) -> Option<Self> {
        let mut p = std::ptr::null_mut();
        // SAFETY: cadena terminada en nulo; Windows reserva el resultado, que libera `Drop`.
        (unsafe { ConvertStringSidToSidW(wide(s).as_ptr(), &mut p) } != 0).then_some(Self(p))
    }

    /// Dominio y nombre, en el idioma de este Windows.
    pub fn account(&self) -> Option<(String, String)> {
        let (mut name, mut domain) = ([0u16; 256], [0u16; 256]);
        let (mut n, mut d, mut kind) = (256, 256, 0);
        // SAFETY: tamaños reales de los dos buffers.
        let ok = unsafe {
            LookupAccountSidW(
                std::ptr::null(),
                self.0,
                name.as_mut_ptr(),
                &mut n,
                domain.as_mut_ptr(),
                &mut d,
                &mut kind,
            )
        };
        let text = |b: &[u16], n: u32| String::from_utf16_lossy(&b[..(n as usize).min(b.len())]);
        (ok != 0).then(|| (text(&domain, d), text(&name, n)))
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: reservado por ConvertStringSidToSidW.
        unsafe { LocalFree(self.0) };
    }
}

/// Quién ejecuta este programa. No sale de este equipo ni va al registro.
pub fn my_sid() -> Option<String> {
    // SAFETY: el identificador del proceso no se cierra y el del token sí; el buffer está alineado
    // para TOKEN_USER y la cadena se copia antes de liberarla.
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let (mut b, mut n) = ([0u64; 32], 0);
        let ok = GetTokenInformation(token, TokenUser, b.as_mut_ptr().cast(), size_of_val(&b) as u32, &mut n) != 0;
        CloseHandle(token);
        let mut s = std::ptr::null_mut();
        if !ok || ConvertSidToStringSidW((*b.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut s) == 0 {
            return None;
        }
        let len = (0..).take_while(|i| *s.add(*i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
        LocalFree(s.cast());
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_accounts() {
        assert!(my_sid().unwrap().starts_with("S-1-"));
        assert!(Sid::parse(&my_sid().unwrap()).unwrap().account().is_some());
        let (domain, name) = Sid::parse("S-1-5-32-559").unwrap().account().unwrap();
        assert!(!domain.is_empty() && !name.is_empty());
        assert!(Sid::parse("S-1-5-32-559 & calc").is_none() && Sid::parse("").is_none());
    }
}
