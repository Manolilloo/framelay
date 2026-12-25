//! Decide qué perfil y qué opciones están vigentes. Lógica pura, sin Windows.

use framelay_config::{Config, Effective, GLOBAL, Overlay, Style};
use framelay_hotkeys::Action;
use framelay_process::{Active, App, Evidence, Key, Rule};
use serde::Serialize;
use std::collections::BTreeMap;

pub enum Event {
    Config(Box<Config>),
    App(Option<Active>),
    Action(Action),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppView {
    pub pid: u32,
    /// Solo el nombre: la ruta puede contener datos personales.
    pub exe: String,
    pub game: Option<Evidence>,
    pub foreground: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PageView {
    pub name: String,
    pub index: usize,
    pub count: usize,
    pub metrics: Vec<String>,
    /// Cómo se colocan, tal como está en la configuración.
    pub design: Option<Style>,
}

/// Todo lo que necesita saber quien muestre los datos.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    pub app: Option<AppView>,
    pub profile: String,
    /// Elegido con la tecla, no por la aplicación.
    pub manual_profile: bool,
    pub visible: bool,
    pub page: PageView,
    pub graphs: bool,
    pub graph_metrics: Vec<String>,
    pub extra_monitoring: bool,
    pub overlay: Overlay,
    /// Aspecto. El motor no sabe qué significa cada clave.
    pub style: BTreeMap<String, Style>,
    /// Aumenta cada vez que se pide reiniciar la presentación.
    pub presentation: u32,
}

/// Aplicaciones de las que se recuerda lo decidido con las teclas.
const REMEMBERED: usize = 16;

/// Lo decidido con las teclas. Vale para la aplicación en la que se decidió, hasta que se cierra.
#[derive(Clone, Debug, Default, PartialEq)]
struct Choice {
    /// Perfil elegido, por nombre.
    profile: Option<String>,
    visible: Option<bool>,
    graphs: Option<bool>,
    page: Option<usize>,
}

pub struct Controller {
    config: Config,
    active: Option<Active>,
    effective: Effective,
    now: Choice,
    /// Las demás aplicaciones, de la más antigua a la más reciente. `None`: ninguna activa.
    others: Vec<(Option<Key>, Choice)>,
    extra: bool,
    presentation: u32,
}

impl Controller {
    pub fn new(config: Config) -> Self {
        let effective = config.effective(None);
        Self { config, active: None, effective, now: Choice::default(), others: vec![], extra: false, presentation: 0 }
    }

    pub fn effective(&self) -> &Effective {
        &self.effective
    }

    /// Lo que dice la configuración sobre una aplicación.
    pub fn rule(&self, a: &App) -> Rule {
        let p = self.config.find(&a.exe, a.path.as_deref());
        Rule { has_profile: p.is_some(), game: p.and_then(|p| p.game) }
    }

    fn automatic(&self) -> String {
        let a = self.active.as_ref().map(|a| &a.app);
        a.and_then(|a| self.config.find(&a.exe, a.path.as_deref())).map_or(GLOBAL.into(), |p| p.name.clone())
    }

    fn refresh(&mut self) {
        // Un perfil elegido a mano puede haberse borrado del archivo.
        self.now.profile = self.now.profile.take().filter(|n| n == GLOBAL || self.config.profile(n).is_some());
        let name = self.now.profile.clone().unwrap_or_else(|| self.automatic());
        let new = self.config.effective(self.config.profile(&name));
        // Si se elige otra para empezar, se quiere ver esa.
        if new.name != self.effective.name || new.start != self.effective.start {
            self.now.page = None;
        }
        self.now.page = self.now.page.map(|p| p.min(new.pages.len() - 1));
        self.effective = new;
    }

    pub fn handle(&mut self, e: Event) {
        match e {
            Event::Config(c) => self.config = *c,
            Event::App(a) => {
                let id = |a: &Option<Active>| a.as_ref().map(|a| a.app.key);
                let (old, new) = (id(&self.active), id(&a));
                self.active = a;
                if new != old {
                    self.switch(old, new);
                }
            }
            Event::Action(a) => return self.act(a),
        }
        self.refresh();
    }

    /// Guarda lo decidido en una aplicación y recupera lo de la otra. La clave incluye la hora de
    /// inicio: si se cerró y se volvió a abrir, empieza de cero.
    fn switch(&mut self, old: Option<Key>, new: Option<Key>) {
        let i = self.others.iter().position(|(k, _)| *k == new);
        let back = i.map(|i| self.others.remove(i).1).unwrap_or_default();
        let page = back.page;
        let left = std::mem::replace(&mut self.now, back);
        if left != Choice::default() {
            if self.others.len() == REMEMBERED {
                self.others.remove(0);
            }
            self.others.push((old, left));
        }
        self.refresh();
        // `refresh` vuelve a la primera página al cambiar de perfil.
        self.now.page = page.map(|p| p.min(self.effective.pages.len() - 1));
    }

    fn act(&mut self, a: Action) {
        let v = self.view();
        match a {
            Action::ToggleOverlay => self.now.visible = Some(!v.visible),
            Action::ShowOverlay => self.now.visible = Some(true),
            Action::HideOverlay => self.now.visible = Some(false),
            Action::NextPage => self.now.page = Some((v.page.index + 1) % v.page.count),
            Action::ToggleExtraMonitoring => self.extra = !self.extra,
            Action::ToggleGraphs => self.now.graphs = Some(!v.graphs),
            Action::RestartPresentation => self.presentation = self.presentation.wrapping_add(1),
            Action::NextProfile => {
                let all: Vec<&str> =
                    std::iter::once(GLOBAL).chain(self.config.profiles.iter().map(|p| p.name.as_str())).collect();
                let now = all.iter().position(|n| *n == self.effective.name).unwrap_or(0);
                let next = all[(now + 1) % all.len()].to_owned();
                self.now.profile = Some(next).filter(|n| *n != self.automatic());
                self.refresh();
            }
        }
    }

    pub fn view(&self) -> View {
        let e = &self.effective;
        let index = self.now.page.unwrap_or(e.start);
        let page = &e.pages[index];
        View {
            app: self.active.as_ref().map(|a| AppView {
                pid: a.app.key.pid,
                exe: a.app.exe.clone(),
                game: a.game,
                foreground: a.foreground,
            }),
            profile: e.name.clone(),
            manual_profile: self.now.profile.is_some(),
            visible: self.now.visible.unwrap_or(e.visible),
            page: PageView {
                name: page.name.clone(),
                index,
                count: e.pages.len(),
                metrics: page.metrics.clone(),
                design: page.design.clone(),
            },
            graphs: self.now.graphs.unwrap_or(e.graphs),
            graph_metrics: e.graph_metrics.clone(),
            extra_monitoring: self.extra,
            overlay: e.overlay.clone(),
            style: e.style.clone(),
            presentation: self.presentation,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use framelay_process::Key;

    const TEXT: &str = r#"
version = 1
[global]
pages = [{ name = "A", metrics = ["CPU.Usage.Total"] }, { name = "B", metrics = ["GPU.Power"] }]
[[profiles]]
name = "Uno"
match = ["uno.exe"]
visible = false
[[profiles]]
name = "Dos"
match = ["dos.exe"]
pages = [{ name = "Solo", metrics = ["Memory.Usage"] }]
"#;

    fn ctl() -> Controller {
        Controller::new(Config::parse(TEXT).unwrap())
    }

    fn app(pid: u32, exe: &str) -> Event {
        let app = App { key: Key { pid, started: 1 }, exe: exe.into(), path: None };
        Event::App(Some(Active { app, game: Some(Evidence::WindowsGameList), foreground: true }))
    }

    #[test]
    fn profile_follows_the_application() {
        let mut c = ctl();
        assert_eq!(c.view().profile, GLOBAL);
        c.handle(app(1, "UNO.exe"));
        assert_eq!((c.view().profile.as_str(), c.view().visible), ("Uno", false));
        c.handle(app(2, "otro.exe"));
        assert_eq!(c.view().profile, GLOBAL);
        c.handle(app(3, "dos.exe"));
        assert_eq!(c.view().page.name, "Solo");
        c.handle(Event::App(None));
        assert_eq!((c.view().profile.as_str(), c.view().app), (GLOBAL, None));
    }

    #[test]
    fn manual_choices_last_until_the_application_changes() {
        let mut c = ctl();
        c.handle(app(1, "uno.exe"));
        c.handle(Event::Action(Action::ToggleOverlay));
        c.handle(Event::Action(Action::NextProfile));
        let v = c.view();
        assert_eq!((v.profile.as_str(), v.manual_profile, v.visible), ("Dos", true, true));
        c.handle(app(1, "uno.exe")); // misma aplicación: por ejemplo, al volver a su ventana
        assert_eq!(c.view().profile, "Dos");
        c.handle(app(7, "uno.exe")); // se cerró y se volvió a abrir
        let v = c.view();
        assert_eq!((v.profile.as_str(), v.manual_profile, v.visible), ("Uno", false, false));
    }

    #[test]
    fn each_application_remembers_what_was_decided_in_it() {
        let mut c = ctl();
        c.handle(app(1, "juego.exe"));
        c.handle(Event::Action(Action::HideOverlay));
        c.handle(Event::Action(Action::NextPage));
        c.handle(app(2, "dos.exe")); // otra aplicación con perfil: se ve
        assert_eq!((c.view().visible, c.view().page.name.as_str()), (true, "Solo"));
        c.handle(app(1, "juego.exe"));
        assert_eq!((c.view().visible, c.view().page.name.as_str()), (false, "B"), "sigue como se dejó");
        c.handle(Event::App(None));
        assert_eq!((c.view().visible, c.view().page.index), (true, 0));
        for pid in 10..100 {
            c.handle(app(pid, "otro.exe"));
            c.handle(Event::Action(Action::HideOverlay));
        }
        assert_eq!(c.others.len(), REMEMBERED);
        c.handle(app(1, "juego.exe"));
        assert!(c.view().visible, "lo más antiguo se olvida");
    }

    #[test]
    fn choosing_the_first_page_shows_it_now() {
        let mut c = ctl();
        c.handle(app(1, "juego.exe"));
        c.handle(Event::Action(Action::NextPage));
        assert_eq!(c.view().page.name, "B");
        let with = |page: &str| {
            let t = TEXT.replace("[global]", &format!("[global]\npage = \"{page}\""));
            Event::Config(Box::new(Config::parse(&t).unwrap()))
        };
        c.handle(with("A"));
        assert_eq!(c.view().page.name, "B", "ya era la primera: se respeta la tecla");
        c.handle(with("B"));
        c.handle(Event::Action(Action::NextPage));
        assert_eq!(c.view().page.name, "A");
        c.handle(with("A"));
        assert_eq!(c.view().page.name, "A");
        c.handle(with("B"));
        assert_eq!(c.view().page.name, "B");
    }

    #[test]
    fn cycling_profiles_returns_to_automatic() {
        let mut c = ctl();
        c.handle(app(1, "uno.exe"));
        let seen: Vec<_> = (0..3)
            .map(|_| {
                c.handle(Event::Action(Action::NextProfile));
                (c.view().profile, c.view().manual_profile)
            })
            .collect();
        assert_eq!(seen, [("Dos".into(), true), (GLOBAL.into(), true), ("Uno".into(), false)]);
    }

    #[test]
    fn pages_wrap_and_survive_config_changes() {
        let mut c = ctl();
        c.handle(Event::Action(Action::NextPage));
        assert_eq!(c.view().page.name, "B");
        c.handle(Event::Config(Box::new(Config::parse(TEXT).unwrap())));
        assert_eq!(c.view().page.name, "B", "guardar el archivo no cambia de página");
        let short = "version = 1\n[global]\npages = [{ name = \"Z\", metrics = [\"CPU.Usage.Total\"] }]";
        c.handle(Event::Config(Box::new(Config::parse(short).unwrap())));
        assert_eq!((c.view().page.name.as_str(), c.view().page.index), ("Z", 0));
        c.handle(Event::Action(Action::NextPage));
        assert_eq!(c.view().page.index, 0);
    }

    #[test]
    fn deleting_the_chosen_profile_falls_back() {
        let mut c = ctl();
        c.handle(Event::Action(Action::NextProfile));
        assert_eq!(c.view().profile, "Uno");
        c.handle(Event::Config(Box::new(Config::parse("version = 1").unwrap())));
        assert_eq!((c.view().profile.as_str(), c.view().manual_profile), (GLOBAL, false));
    }

    #[test]
    fn remaining_actions() {
        let mut c = ctl();
        for a in [Action::HideOverlay, Action::ToggleGraphs, Action::ToggleExtraMonitoring, Action::RestartPresentation]
        {
            c.handle(Event::Action(a));
        }
        let v = c.view();
        assert_eq!((v.visible, v.graphs, v.extra_monitoring, v.presentation), (false, true, true, 1));
        c.handle(Event::Action(Action::ShowOverlay));
        assert!(c.view().visible);
    }
}
