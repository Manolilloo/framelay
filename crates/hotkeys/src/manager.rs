use crate::{Action, Chord};
use serde::Serialize;
use std::collections::BTreeMap;
use windows_sys::Win32::{
    Foundation::GetLastError,
    UI::Input::KeyboardAndMouse::{GetKeyboardLayout, MOD_NOREPEAT, RegisterHotKey, ToUnicodeEx, UnregisterHotKey},
};

const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;
/// Límite documentado para identificadores de aplicaciones.
const MAX_ID: i32 = 0xBFFF;

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// Otra aplicación, u otra instancia, ya usa la combinación.
    InUse,
    Other(u32),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InUse => write!(f, "otra aplicación ya usa esta combinación"),
            Self::Other(e) => write!(f, "Windows la rechazó (error {e})"),
        }
    }
}

pub trait Registrar {
    fn register(&mut self, id: i32, chord: Chord) -> Result<(), Failure>;
    fn unregister(&mut self, id: i32);
}

/// Asocia las teclas al hilo actual: hay que crearlo y usarlo en el hilo con bucle de mensajes.
#[derive(Default)]
pub struct WindowsRegistrar(std::marker::PhantomData<*const ()>);

impl Registrar for WindowsRegistrar {
    fn register(&mut self, id: i32, chord: Chord) -> Result<(), Failure> {
        let (modifiers, key) = chord.codes();
        // SAFETY: sin ventana; el mensaje llega a la cola de este hilo.
        if unsafe { RegisterHotKey(std::ptr::null_mut(), id, modifiers | MOD_NOREPEAT, key) } != 0 {
            return Ok(());
        }
        // SAFETY: error de la llamada anterior.
        Err(match unsafe { GetLastError() } {
            ERROR_HOTKEY_ALREADY_REGISTERED => Failure::InUse,
            e => Failure::Other(e),
        })
    }

    fn unregister(&mut self, id: i32) {
        // SAFETY: mismo hilo que la registró.
        unsafe { UnregisterHotKey(std::ptr::null_mut(), id) };
    }
}

/// Carácter que se dejaría de poder escribir: AltGr equivale a Ctrl+Alt (p. ej. `@` o `€`).
pub fn alt_gr_character(chord: Chord) -> Option<char> {
    if !chord.is_alt_gr() {
        return None;
    }
    let mut keys = [0u8; 256];
    for vk in [0x11, 0xA2, 0x12, 0xA5] {
        keys[vk] = 0x80;
    }
    if chord.codes().0 & 4 != 0 {
        keys[0x10] = 0x80;
    }
    let mut out = [0u16; 8];
    // SAFETY: buffers del tamaño indicado; el bit 2 evita alterar el estado del teclado.
    let n = unsafe {
        ToUnicodeEx(chord.codes().1, 0, keys.as_ptr(), out.as_mut_ptr(), out.len() as i32, 4, GetKeyboardLayout(0))
    };
    let c = char::decode_utf16(out).next()?.ok()?;
    // Un valor negativo es una tecla muerta, que también se perdería.
    (n != 0 && !c.is_control()).then_some(c)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    pub action: Action,
    pub chord: String,
    /// `None` si está registrada y funciona.
    pub problem: Option<String>,
}

/// Mantiene registradas las teclas pedidas y libera todas al soltarse.
pub struct Manager<R: Registrar> {
    registrar: R,
    active: BTreeMap<Action, (Chord, i32)>,
    failed: BTreeMap<Action, (Chord, Failure)>,
    next_id: i32,
}

impl<R: Registrar> Manager<R> {
    pub fn new(registrar: R) -> Self {
        Self { registrar, active: BTreeMap::new(), failed: BTreeMap::new(), next_id: 1 }
    }

    /// Cambia al conjunto pedido tocando solo las diferencias.
    /// Primero libera, para poder intercambiar combinaciones entre acciones.
    pub fn apply(&mut self, wanted: &BTreeMap<Action, Chord>) {
        // Se llama en cada vuelta: con el mismo conjunto no hace nada, ni reintenta.
        let current = self.active.iter().map(|(a, (c, _))| (a, c)).chain(self.failed.iter().map(|(a, (c, _))| (a, c)));
        if current.clone().count() == wanted.len() && current.into_iter().all(|(a, c)| wanted.get(a) == Some(c)) {
            return;
        }
        let reg = &mut self.registrar;
        self.active.retain(|a, (c, id)| {
            let keep = wanted.get(a) == Some(c);
            if !keep {
                reg.unregister(*id);
            }
            keep
        });
        self.failed.clear();
        for (a, c) in wanted {
            if !self.active.contains_key(a) {
                self.register(*a, *c);
            }
        }
    }

    fn register(&mut self, action: Action, chord: Chord) {
        // Nunca se reutiliza un identificador reciente: un mensaje antiguo todavía en la
        // cola no puede ejecutar la acción equivocada.
        let id = self.next_id;
        self.next_id = if id >= MAX_ID { 1 } else { id + 1 };
        match self.registrar.register(id, chord) {
            Ok(()) => {
                self.failed.remove(&action);
                self.active.insert(action, (chord, id));
            }
            Err(e) => {
                self.failed.insert(action, (chord, e));
            }
        }
    }

    /// Reintenta las que fallaron. Devuelve las recuperadas.
    pub fn retry(&mut self) -> Vec<Action> {
        let pending: Vec<_> = self.failed.iter().map(|(a, (c, _))| (*a, *c)).collect();
        pending
            .into_iter()
            .filter(|(a, c)| {
                self.register(*a, *c);
                self.active.contains_key(a)
            })
            .map(|(a, _)| a)
            .collect()
    }

    pub fn has_failures(&self) -> bool {
        !self.failed.is_empty()
    }

    pub fn action(&self, id: i32) -> Option<Action> {
        self.active.iter().find(|(_, (_, i))| *i == id).map(|(a, _)| *a)
    }

    pub fn status(&self) -> Vec<Status> {
        let ok = self.active.iter().map(|(a, (c, _))| (*a, *c, None));
        let bad = self.failed.iter().map(|(a, (c, e))| (*a, *c, Some(e.to_string())));
        let mut v: Vec<_> =
            ok.chain(bad).map(|(action, c, problem)| Status { action, chord: c.to_string(), problem }).collect();
        v.sort_by_key(|s| s.action);
        v
    }
}

impl<R: Registrar> Drop for Manager<R> {
    fn drop(&mut self) {
        for (_, id) in self.active.values() {
            self.registrar.unregister(*id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap, rc::Rc};

    /// Simula Windows: una combinación solo puede tener un dueño.
    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<HashMap<Chord, i32>>>);

    impl Registrar for Fake {
        fn register(&mut self, id: i32, c: Chord) -> Result<(), Failure> {
            let mut m = self.0.borrow_mut();
            if m.contains_key(&c) {
                return Err(Failure::InUse);
            }
            m.insert(c, id);
            Ok(())
        }
        fn unregister(&mut self, id: i32) {
            self.0.borrow_mut().retain(|_, i| *i != id);
        }
    }

    fn set(v: &[(Action, &str)]) -> BTreeMap<Action, Chord> {
        v.iter().map(|(a, c)| (*a, c.parse().unwrap())).collect()
    }

    #[test]
    fn conflict_is_reported_and_recovered() {
        let os = Fake::default();
        os.0.borrow_mut().insert("F23".parse().unwrap(), -1); // otra aplicación
        let mut m = Manager::new(os.clone());
        m.apply(&set(&[(Action::ToggleOverlay, "F23"), (Action::NextPage, "F24")]));
        assert_eq!(m.status().iter().map(|s| s.problem.is_some()).collect::<Vec<_>>(), [true, false]);
        assert!(m.retry().is_empty());
        os.0.borrow_mut().remove(&"F23".parse().unwrap());
        assert_eq!(m.retry(), [Action::ToggleOverlay]);
        assert!(!m.has_failures());
    }

    #[test]
    fn swapping_chords_between_actions_works() {
        let mut m = Manager::new(Fake::default());
        m.apply(&set(&[(Action::ToggleOverlay, "F1"), (Action::NextPage, "F2")]));
        m.apply(&set(&[(Action::ToggleOverlay, "F2"), (Action::NextPage, "F1")]));
        assert!(!m.has_failures());
    }

    #[test]
    fn unchanged_keys_are_not_touched_and_old_messages_are_ignored() {
        let os = Fake::default();
        let mut m = Manager::new(os.clone());
        m.apply(&set(&[(Action::ToggleOverlay, "F1"), (Action::NextPage, "F2")]));
        let id = |c: &str| os.0.borrow()[&c.parse::<Chord>().unwrap()];
        let (kept, old) = (id("F1"), id("F2"));
        m.apply(&set(&[(Action::ToggleOverlay, "F1"), (Action::NextPage, "F3")]));
        assert_eq!(id("F1"), kept);
        assert_eq!((m.action(kept), m.action(old)), (Some(Action::ToggleOverlay), None));
    }

    #[test]
    fn everything_taken_by_others_then_freed() {
        let os = Fake::default();
        let keys = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8"];
        let all: Vec<_> = Action::ALL.into_iter().zip(keys).collect();
        for k in keys {
            os.0.borrow_mut().insert(k.parse().unwrap(), -1);
        }
        let mut m = Manager::new(os.clone());
        for _ in 0..50 {
            m.apply(&set(&all));
            assert!(m.retry().is_empty());
        }
        assert!(m.status().iter().all(|s| s.problem.is_some()) && m.status().len() == 8);
        // Un perfil que pide otras teclas funciona aunque las anteriores sigan ocupadas.
        m.apply(&set(&[(Action::NextPage, "F20")]));
        assert!(!m.has_failures());
        m.apply(&set(&all));
        os.0.borrow_mut().retain(|_, id| *id != -1);
        assert_eq!(m.retry().len(), 8);
        drop(m);
        assert!(os.0.borrow().is_empty(), "no queda ninguna tecla retenida");
    }

    #[test]
    fn profiles_with_their_own_keys_changing_thousands_of_times() {
        let os = Fake::default();
        os.0.borrow_mut().insert("F9".parse().unwrap(), -1);
        let mut m = Manager::new(os.clone());
        let a = set(&[(Action::ToggleOverlay, "F1"), (Action::NextPage, "F2")]);
        let b = set(&[(Action::ToggleOverlay, "F2"), (Action::NextPage, "F9")]);
        for _ in 0..30_000 {
            m.apply(&a);
            m.apply(&b);
        }
        assert_eq!(os.0.borrow().len(), 2, "F2 y la ajena");
        let id = os.0.borrow()[&"F2".parse::<Chord>().unwrap()];
        assert!((1..=MAX_ID).contains(&id), "Windows no admite identificadores mayores");
        assert_eq!(m.action(id), Some(Action::ToggleOverlay));
    }

    #[test]
    fn everything_is_released_on_drop() {
        let os = Fake::default();
        let mut m = Manager::new(os.clone());
        m.apply(&set(&[(Action::ToggleOverlay, "F1"), (Action::NextPage, "F2")]));
        drop(m);
        assert!(os.0.borrow().is_empty());
    }
}
