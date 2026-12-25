//! Qué hacer cuando falla el dibujo. Lógica pura.

use crate::render::Kind;
use std::time::Duration;

/// La primera gasta la mitad de CPU y la sexta parte de memoria: para unas líneas de texto que
/// cambian pocas veces por segundo, la GPU no compensa.
const MAIN: Kind = Kind::Layered;
const SPARE: Kind = Kind::Gpu;
/// Tras estos fallos seguidos se pasa al respaldo.
const CHANCES: u32 = 3;
const MIN_WAIT: Duration = Duration::from_millis(500);
const MAX_WAIT: Duration = Duration::from_secs(30);

pub struct Recovery {
    fixed: Option<Kind>,
    failures: u32,
    kind: Kind,
}

impl Recovery {
    /// `fixed`: técnica obligatoria, para pruebas.
    pub fn new(fixed: Option<Kind>) -> Self {
        Self { fixed, failures: 0, kind: fixed.unwrap_or(MAIN) }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn worked(&mut self) {
        self.failures = 0;
    }

    /// Un reinicio del driver se arregla a la primera; lo demás espera cada vez más.
    pub fn failed(&mut self) -> Duration {
        self.failures += 1;
        if self.fixed.is_none() && self.kind == MAIN && self.failures >= CHANCES {
            self.kind = SPARE;
            self.failures = 0;
            return Duration::ZERO;
        }
        (MIN_WAIT * (1 << (self.failures - 1).min(8))).min(MAX_WAIT)
    }

    /// El usuario pide empezar de cero: se da otra oportunidad a la principal.
    pub fn restart(&mut self) {
        *self = Self::new(self.fixed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_only_after_repeated_failures() {
        let ms = Duration::from_millis;
        let mut r = Recovery::new(None);
        assert_eq!(r.failed(), ms(500));
        r.worked();
        assert_eq!((r.failed(), r.failed(), r.kind()), (ms(500), ms(1000), MAIN));
        assert_eq!((r.failed(), r.kind()), (Duration::ZERO, SPARE));
        for _ in 0..50 {
            assert!(r.failed() <= MAX_WAIT);
        }
        assert_eq!(r.kind(), SPARE);
        r.restart();
        assert_eq!(r.kind(), MAIN);
        let mut f = Recovery::new(Some(MAIN));
        let _ = (0..9).map(|_| f.failed()).max();
        assert_eq!(f.kind(), MAIN);
    }
}
