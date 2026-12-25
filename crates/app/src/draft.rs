//! Los diseños que se están editando: selección, cambios y deshacer. Sin nada de Windows.

use framelay_osd::{Design, Piece};
use serde_json::{Value, json};

/// Una página del perfil.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub design: Design,
}

type Moment = (Vec<Sheet>, usize, Option<usize>);

#[derive(Default)]
pub struct Draft {
    pub sheets: Vec<Sheet>,
    pub tab: usize,
    /// Pieza elegida.
    pub chosen: Option<usize>,
    /// Lo último guardado: con eso se compara y a eso se vuelve al cancelar.
    saved: Moment,
    past: Vec<Moment>,
    future: Vec<Moment>,
}

/// Cambios que se pueden deshacer.
const STEPS: usize = 100;
pub const NAME: usize = 24;

impl Draft {
    /// Lo que dice la configuración. Si no trae nada nuevo, no se pierde lo que se está haciendo.
    pub fn load(&mut self, sheets: Vec<Sheet>, tab: usize) {
        if self.saved.0 != sheets {
            let chosen = self.chosen;
            *self = Self { sheets: sheets.clone(), saved: (sheets, tab, None), ..Self::default() };
            self.chosen = chosen.filter(|c| self.design().is_some_and(|d| *c < d.pieces.len()));
        }
        if self.tab != tab.min(self.sheets.len().saturating_sub(1)) {
            self.open(tab);
        }
    }

    pub fn open(&mut self, tab: usize) {
        (self.tab, self.chosen) = (tab.min(self.sheets.len().saturating_sub(1)), None);
        // Mirar otro diseño no es un cambio que deshacer.
        (self.saved.1, self.saved.2) = (self.tab, None);
    }

    pub fn design(&self) -> Option<&Design> {
        self.sheets.get(self.tab).map(|s| &s.design)
    }

    pub fn design_mut(&mut self) -> Option<&mut Design> {
        self.sheets.get_mut(self.tab).map(|s| &mut s.design)
    }

    pub fn piece(&self) -> Option<&Piece> {
        self.design()?.pieces.get(self.chosen?)
    }

    pub fn piece_mut(&mut self) -> Option<&mut Piece> {
        let i = self.chosen?;
        self.design_mut()?.pieces.get_mut(i)
    }

    /// La pone en ese sitio y la deja elegida.
    pub fn insert(&mut self, at: usize, p: Piece) {
        if let Some(d) = self.design_mut() {
            let at = at.min(d.pieces.len());
            d.pieces.insert(at, p);
            self.chosen = Some(at);
        }
    }

    pub fn remove(&mut self, i: usize) -> Option<Piece> {
        let d = self.design_mut().filter(|d| i < d.pieces.len())?;
        let p = d.pieces.remove(i);
        self.chosen = None;
        Some(p)
    }

    pub fn shift(&mut self, from: usize, to: usize) {
        if let Some(p) = self.remove(from) {
            self.insert(to, p);
        }
    }

    /// Un nombre que no tenga otra página: por él se sabe con cuál empezar.
    pub fn free_name(&self, want: &str, except: Option<usize>) -> String {
        let want = want.trim();
        let want: String = if want.is_empty() { "Sin nombre" } else { want }.chars().take(NAME).collect();
        let used = |n: &str| self.sheets.iter().enumerate().any(|(i, s)| Some(i) != except && s.name == n);
        let short: String = want.chars().take(NAME - 3).collect();
        let more = (2..).map(|n| format!("{} {n}", short.trim_end()));
        std::iter::once(want).chain(more).find(|n| !used(n)).unwrap_or_default()
    }

    fn moment(&self) -> Moment {
        (self.sheets.clone(), self.tab, self.chosen)
    }

    fn put(&mut self, m: Moment) {
        (self.sheets, self.tab, self.chosen) = m;
    }

    /// Da por bueno lo hecho. Devuelve si hay algo que guardar.
    pub fn commit(&mut self) -> bool {
        for s in &mut self.sheets {
            // Como quedará escrito: así, lo que devuelva el motor será igual.
            if let Some(d) = Design::read(&s.design.write(), &Design::default()) {
                s.design = d;
            }
        }
        if self.sheets == self.saved.0 {
            self.saved.2 = self.chosen;
            return false;
        }
        let now = self.moment();
        self.past.push(std::mem::replace(&mut self.saved, now));
        if self.past.len() > STEPS {
            self.past.remove(0);
        }
        self.future.clear();
        true
    }

    /// Vuelve a lo último guardado: un gesto cancelado no deja rastro.
    pub fn revert(&mut self) {
        self.put(self.saved.clone());
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self, forward: bool) -> bool {
        let (from, to) = if forward { (&mut self.future, &mut self.past) } else { (&mut self.past, &mut self.future) };
        let Some(m) = from.pop() else { return false };
        to.push(std::mem::replace(&mut self.saved, m.clone()));
        self.put(m);
        true
    }

    /// Las páginas tal como se guardan. `kept` devuelve la que ya estaba escrita si no ha cambiado: así
    /// un diseño incluido sigue llamándose por su nombre.
    pub fn value(&self, kept: impl Fn(&Sheet) -> Option<Value>) -> Value {
        let new = |s: &Sheet| json!({ "name": s.name, "metrics": s.design.needs(), "design": s.design.write() });
        self.sheets.iter().map(|s| kept(s).unwrap_or_else(|| new(s))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use framelay_osd::Kind;

    fn sheets() -> Vec<Sheet> {
        ["compact", "fps"].map(|n| Sheet { name: n.into(), design: Design::preset(n).unwrap() }).into()
    }

    fn draft() -> Draft {
        let mut d = Draft::default();
        d.load(sheets(), 0);
        d
    }

    #[test]
    fn every_change_can_be_undone_and_redone() {
        let mut d = draft();
        assert!(!d.commit() && !d.can_undo());
        d.insert(1, Piece::new(Kind::Sep));
        assert!(d.commit());
        d.shift(1, 3);
        assert!(d.commit());
        assert_eq!((d.chosen, d.piece().unwrap().kind), (Some(3), Kind::Sep));
        assert!(d.undo(false) && d.design().unwrap().pieces[1].kind == Kind::Sep);
        assert!(d.undo(false) && !d.undo(false));
        assert_eq!(d.sheets, sheets());
        assert!(d.undo(true) && d.undo(true) && !d.undo(true));
        assert_eq!(d.design().unwrap().pieces[3].kind, Kind::Sep);
        d.undo(false);
        d.remove(0);
        d.commit();
        assert!(!d.can_redo(), "tras un cambio nuevo no hay nada que rehacer");
    }

    #[test]
    fn a_cancelled_gesture_leaves_no_trace() {
        let mut d = draft();
        d.chosen = Some(2);
        d.commit();
        d.shift(2, 0);
        d.revert();
        assert_eq!((d.sheets == sheets(), d.chosen, d.commit(), d.can_undo()), (true, Some(2), false, false));
    }

    #[test]
    fn what_the_engine_answers_does_not_interrupt() {
        let mut d = draft();
        d.design_mut().unwrap().at = (1.0 / 3.0, 0.0);
        d.chosen = Some(1);
        d.commit();
        let saved = d.sheets.clone();
        d.insert(0, Piece::new(Kind::Sep));
        d.load(saved, 0);
        assert_eq!((d.design().unwrap().pieces.len(), d.can_undo()), (6, true), "a medio gesto");
        d.load(sheets(), 1);
        assert_eq!((d.tab, d.can_undo(), d.sheets.clone()), (1, false, sheets()), "otro ha cambiado el archivo");
        d.load(vec![], 5);
        assert!(d.design().is_none() && d.remove(0).is_none());
    }

    #[test]
    fn names_are_not_repeated() {
        let d = draft();
        assert_eq!((d.free_name("fps", None), d.free_name("fps", Some(1))), ("fps 2".into(), "fps".into()));
        assert_eq!(d.free_name("  ", None), "Sin nombre");
        assert_eq!(d.free_name(&"ñ".repeat(99), None).chars().count(), NAME);
    }
}
