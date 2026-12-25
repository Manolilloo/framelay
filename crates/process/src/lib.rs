//! Qué aplicación se está usando y si es un juego.
//! Solo se consulta a Windows: no se abre la memoria de ningún proceso ni se instalan hooks.

mod desktop;

pub use desktop::Desktop;

use serde::Serialize;

/// Identidad de un proceso. La hora de creación evita confundirlo con otro que reutilice su PID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub pid: u32,
    pub started: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub key: Key,
    pub exe: String,
    /// `None` si Windows no permite consultarla.
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub app: App,
    /// Ocupa todo el monitor, sin bordes.
    pub fullscreen: bool,
    /// Windows indica Direct3D en pantalla completa exclusiva.
    pub exclusive: bool,
}

/// Lo que se pregunta al sistema. Se sustituye en las pruebas.
pub trait System {
    fn foreground(&mut self) -> Option<Seen>;
    fn alive(&mut self, key: Key) -> bool;
    /// Windows la tiene registrada como juego.
    fn listed_game(&mut self, path: &str) -> bool;
}

/// Por qué se considera un juego.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    Profile,
    WindowsGameList,
    GameLibrary,
    ExclusiveFullscreen,
}

/// Lo que dice la configuración sobre una aplicación.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rule {
    pub has_profile: bool,
    pub game: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Active {
    pub app: App,
    pub game: Option<Evidence>,
    /// `false` si el juego sigue abierto, pero se está usando otra ventana.
    pub foreground: bool,
}

/// Programas que a veces cumplen los indicios sin ser juegos. Windows, por ejemplo, llega a
/// registrar Discord como juego. Un perfil con `game = true` tiene prioridad.
const NOT_GAMES: [&str; 30] = [
    "applicationframehost.exe",
    "brave.exe",
    "chrome.exe",
    "discord.exe",
    "discordcanary.exe",
    "eadesktop.exe",
    "epicgameslauncher.exe",
    "explorer.exe",
    "firefox.exe",
    "galaxyclient.exe",
    "lockapp.exe",
    "mpc-hc64.exe",
    "mpv.exe",
    "msedge.exe",
    "obs64.exe",
    "opera.exe",
    "playnite.desktopapp.exe",
    "playnite.fullscreenapp.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
    "spotify.exe",
    "startmenuexperiencehost.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "textinputhost.exe",
    "ubisoftconnect.exe",
    "vivaldi.exe",
    "vlc.exe",
    "wallpaper32.exe",
    "wallpaper64.exe",
];

const LIBRARIES: [&str; 8] = [
    r"\steamapps\common\",
    r"\epic games\",
    r"\xboxgames\",
    r"\gog galaxy\games\",
    r"\gog games\",
    r"\riot games\",
    r"\ea games\",
    r"\ubisoft game launcher\games\",
];

fn classify(s: &Seen, rule: Rule, sys: &mut impl System) -> Option<Evidence> {
    match rule.game {
        Some(true) => return Some(Evidence::Profile),
        Some(false) => return None,
        None => {}
    }
    if NOT_GAMES.contains(&s.app.exe.to_lowercase().as_str()) {
        return None;
    }
    if let Some(p) = &s.app.path {
        if sys.listed_game(p) {
            return Some(Evidence::WindowsGameList);
        }
        // Las bibliotecas también contienen herramientas: por sí solo no basta.
        let p = p.to_lowercase();
        if s.fullscreen && LIBRARIES.iter().any(|l| p.contains(l)) {
            return Some(Evidence::GameLibrary);
        }
    }
    s.exclusive.then_some(Evidence::ExclusiveFullscreen)
}

/// Decide la aplicación activa. Un juego sigue activo al cambiar de ventana, hasta que se cierra.
#[derive(Default)]
pub struct Tracker {
    game: Option<(App, Evidence)>,
}

impl Tracker {
    pub fn update(&mut self, sys: &mut impl System, rule: impl Fn(&App) -> Rule) -> Option<Active> {
        // Un cambio en la configuración también puede descartar el juego actual.
        // Lo que era un juego solo porque lo decía un perfil deja de serlo al quitarlo.
        let dropped = |a: &App, e: Evidence| match rule(a).game {
            Some(game) => !game,
            None => e == Evidence::Profile,
        };
        if self.game.as_ref().is_some_and(|(a, e)| dropped(a, *e) || !sys.alive(a.key)) {
            self.game = None;
        }
        let seen = sys.foreground();
        if let Some(s) = seen {
            let r = rule(&s.app);
            // Lo que ya se reconoció como juego lo sigue siendo aunque pase a ventana.
            let known = self.game.as_ref().filter(|(a, _)| a.key == s.app.key).map(|g| g.1);
            let game = classify(&s, r, sys).or(known);
            if let Some(e) = game {
                self.game = Some((s.app.clone(), e));
            }
            if game.is_some() || r.has_profile {
                return Some(Active { app: s.app, game, foreground: true });
            }
        }
        self.game.as_ref().map(|(a, e)| Active { app: a.clone(), game: Some(*e), foreground: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        front: Option<Seen>,
        dead: Vec<u32>,
        listed: Vec<&'static str>,
    }

    impl System for Fake {
        fn foreground(&mut self) -> Option<Seen> {
            self.front.clone()
        }
        fn alive(&mut self, k: Key) -> bool {
            !self.dead.contains(&k.pid)
        }
        fn listed_game(&mut self, p: &str) -> bool {
            self.listed.contains(&p)
        }
    }

    fn seen(pid: u32, path: &str) -> Seen {
        let exe = path.rsplit('\\').next().unwrap().to_owned();
        Seen {
            app: App { key: Key { pid, started: 1 }, exe, path: Some(path.into()) },
            fullscreen: false,
            exclusive: false,
        }
    }

    const GAME: &str = r"D:\Demo\juego.exe";
    const PAD: &str = r"C:\Windows\notepad.exe";

    fn none(_: &App) -> Rule {
        Rule::default()
    }

    #[test]
    fn game_stays_active_until_it_closes() {
        let mut s = Fake { listed: vec![GAME], front: Some(seen(1, GAME)), ..Fake::default() };
        let mut t = Tracker::default();
        let a = t.update(&mut s, none).unwrap();
        assert_eq!((a.game, a.foreground), (Some(Evidence::WindowsGameList), true));
        for other in [Some(seen(2, PAD)), None] {
            s.front = other;
            let a = t.update(&mut s, none).unwrap();
            assert_eq!((a.app.key.pid, a.foreground), (1, false));
        }
        s.dead.push(1);
        assert_eq!(t.update(&mut s, none), None);
    }

    #[test]
    fn app_with_profile_is_active_only_while_in_use() {
        let mut s = Fake { listed: vec![GAME], front: Some(seen(1, GAME)), ..Fake::default() };
        let mut t = Tracker::default();
        let rule = |a: &App| Rule { has_profile: a.exe == "notepad.exe", game: None };
        t.update(&mut s, rule);
        s.front = Some(seen(2, PAD));
        let a = t.update(&mut s, rule).unwrap();
        assert_eq!((a.app.key.pid, a.game, a.foreground), (2, None, true));
        s.front = Some(seen(3, r"C:\Windows\explorer.exe"));
        assert_eq!(t.update(&mut s, rule).unwrap().app.key.pid, 1, "vuelve al juego abierto");
    }

    #[test]
    fn evidence_and_exceptions() {
        let mut s = Fake { listed: vec![r"C:\X\Discord.exe"], ..Fake::default() };
        let mut check = |path: &str, full, exclusive, rule| {
            classify(&Seen { fullscreen: full, exclusive, ..seen(1, path) }, rule, &mut s)
        };
        let auto = Rule::default();
        let steam = r"D:\SteamLibrary\steamapps\common\Nuevo\nuevo.exe";
        assert_eq!(check(steam, true, false, auto), Some(Evidence::GameLibrary));
        assert_eq!(check(steam, false, false, auto), None, "puede ser una herramienta");
        assert_eq!(check(PAD, true, false, auto), None, "pantalla completa no significa juego");
        assert_eq!(check(PAD, true, true, auto), Some(Evidence::ExclusiveFullscreen));
        assert_eq!(check(r"C:\X\Discord.exe", false, false, auto), None, "falso positivo de Windows");
        assert_eq!(check(r"C:\X\chrome.exe", true, true, auto), None);
        assert_eq!(check(PAD, false, false, Rule { game: Some(true), ..auto }), Some(Evidence::Profile));
        assert_eq!(check(steam, true, true, Rule { game: Some(false), ..auto }), None);
    }

    #[test]
    fn game_remains_a_game_when_windowed_but_config_can_discard_it() {
        let steam = r"D:\steamapps\common\Nuevo\nuevo.exe";
        let mut s = Fake { front: Some(Seen { fullscreen: true, ..seen(1, steam) }), ..Fake::default() };
        let mut t = Tracker::default();
        assert!(t.update(&mut s, none).is_some());
        s.front = Some(seen(1, steam));
        assert_eq!(t.update(&mut s, none).unwrap().game, Some(Evidence::GameLibrary));
        assert_eq!(t.update(&mut s, |_| Rule { has_profile: false, game: Some(false) }), None);
    }

    #[test]
    fn a_game_named_by_a_profile_is_forgotten_with_it() {
        let mut s = Fake { front: Some(seen(1, PAD)), ..Fake::default() };
        let mut t = Tracker::default();
        let marked = |_: &App| Rule { has_profile: true, game: Some(true) };
        assert_eq!(t.update(&mut s, marked).unwrap().game, Some(Evidence::Profile));
        assert_eq!(t.update(&mut s, none), None, "perfil borrado con la aplicación delante");
        t.update(&mut s, marked);
        s.front = None;
        assert!(t.update(&mut s, marked).is_some(), "sigue abierto en segundo plano");
        assert_eq!(t.update(&mut s, none), None);
        // Un juego de verdad no depende del perfil.
        let mut s = Fake { listed: vec![GAME], front: Some(seen(2, GAME)), ..Fake::default() };
        t.update(&mut s, none);
        s.listed.clear();
        assert_eq!(t.update(&mut s, none).unwrap().game, Some(Evidence::WindowsGameList));
    }

    #[test]
    fn the_last_game_used_wins_and_reused_pid_is_not_confused() {
        let mut s = Fake { listed: vec![GAME], front: Some(seen(1, GAME)), ..Fake::default() };
        let mut t = Tracker::default();
        t.update(&mut s, none);
        let mut again = seen(1, PAD);
        again.app.key.started = 2;
        s.front = Some(again);
        assert_eq!(t.update(&mut s, none).unwrap().app.path.as_deref(), Some(GAME));
        s.front = Some(seen(5, GAME));
        t.update(&mut s, none);
        s.front = None;
        assert_eq!(t.update(&mut s, none).unwrap().app.key.pid, 5);
    }

    /// Juegos que se abren y cierran y ventanas que cambian sin parar, en un orden al azar repetible.
    #[test]
    fn the_active_application_is_always_one_that_makes_sense() {
        let mut s = Fake { listed: vec![GAME], ..Fake::default() };
        let mut t = Tracker::default();
        let mut x = 88_172_645_463_325_252u64;
        let mut roll = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n) as u32
        };
        let mut open: Vec<u32> = vec![];
        let mut next = 1;
        for _ in 0..20_000 {
            match roll(4) {
                0 => {
                    open.push(next);
                    next += 1;
                }
                1 if !open.is_empty() => {
                    // Un juego cerrado puede seguir un instante como ventana activa.
                    let gone = open.remove(roll(open.len() as u64) as usize);
                    s.dead.push(gone);
                }
                _ => {}
            }
            s.front = match roll(3) {
                0 => None,
                1 => Some(seen(1_000_000, PAD)),
                _ if open.is_empty() => None,
                _ => Some(seen(open[roll(open.len() as u64) as usize], GAME)),
            };
            let front = s.front.as_ref().filter(|f| f.app.exe == "juego.exe").map(|f| f.app.key.pid);
            match t.update(&mut s, none) {
                Some(a) => {
                    assert!(open.contains(&a.app.key.pid), "nunca un juego cerrado");
                    assert_eq!((a.foreground, front.unwrap_or(a.app.key.pid)), (front.is_some(), a.app.key.pid));
                }
                None => assert_eq!(front, None),
            }
        }
    }
}
