//! Equipos completos simulados con la configuración que trae el programa: del proveedor a la fila.

use framelay_config::{Config, TEMPLATE};
use framelay_engine::{Engine, EngineConfig};
use framelay_hotkeys::Action;
use framelay_metrics::*;
use framelay_mock::{Behaviour, Mock, rigs};
use framelay_process::{Active, App, Evidence, Key};
use framelay_runtime::{Controller, Event, Row, plan, resolve};
use std::time::{Duration, Instant};

struct Rig {
    engine: Engine,
    controller: Controller,
}

impl Rig {
    fn new(mocks: &[&Mock]) -> Self {
        let ms = Duration::from_millis;
        let cfg = EngineConfig {
            backoff_min: ms(20),
            backoff_max: ms(100),
            supervisor_tick: ms(10),
            ..EngineConfig::default()
        };
        let mut engine = Engine::new(cfg, mocks.iter().map(|m| m.factory()).collect());
        let controller = Controller::new(Config::parse(TEMPLATE).unwrap());
        engine.set_plan(Some(plan(&controller.view(), controller.effective(), vec![])));
        engine.start();
        Self { engine, controller }
    }

    fn handle(&mut self, e: Event) {
        self.controller.handle(e);
        self.engine.set_plan(Some(plan(&self.controller.view(), self.controller.effective(), vec![])));
    }

    fn rows(&self) -> Vec<Row> {
        resolve(&self.controller.view().page.metrics, &self.engine.snapshot(), &self.engine.devices())
    }

    fn row(&self, metric: &str) -> Row {
        self.rows().into_iter().find(|r| r.request == metric).unwrap_or_else(|| panic!("falta {metric}"))
    }

    fn number(&self, metric: &str) -> Option<f64> {
        self.row(metric).sensor?.reading.as_number()
    }
}

#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !f() {
        assert!(Instant::now() < end, "tiempo agotado esperando: {what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn app(pid: u32, exe: &str) -> Event {
    let app = App { key: Key { pid, started: 1 }, exe: exe.into(), path: None };
    Event::App(Some(Active { app, game: Some(Evidence::WindowsGameList), foreground: true }))
}

#[test]
fn default_pages_work_on_every_kind_of_computer() {
    for (cpu, temperature, gpus) in [
        ("amd", true, vec!["nvidia"]),
        ("intel", false, vec!["nvidia"]),
        ("intel", true, vec!["amd"]),
        ("amd", false, vec!["intel"]),
        ("amd", true, vec!["nvidia", "amd"]),
        ("intel", false, vec![]),
    ] {
        let name = format!("{cpu} con {gpus:?}");
        let mut all = vec![rigs::cpu(cpu, 8, temperature), rigs::basics(), rigs::frames()];
        all.extend(gpus.iter().zip(1..).map(|(g, bus)| rigs::gpu(g, bus, 100)));
        // Cada fuente da un valor propio: así se ve de dónde sale cada fila.
        for (m, v) in all.iter().zip([11.0, 22.0, 33.0, 44.0, 55.0]) {
            m.with(|s| (s.value, s.rank) = (v, 100 - v as u64));
        }
        let mut r = Rig::new(&all.iter().collect::<Vec<_>>());
        for page in ["Juego", "Sistema"] {
            assert_eq!(r.controller.view().page.name, page);
            until(&format!("{name}: {page}"), || {
                let rows = r.rows();
                r.engine.providers().iter().all(|p| p.state == framelay_engine::ProviderState::Active)
                    && rows.iter().filter_map(|r| r.sensor.as_ref()).all(|s| s.reading.is_valid())
            });
            for row in r.rows() {
                let v = row.sensor.as_ref().and_then(|s| s.reading.as_number());
                let expected = match row.request.split_once('.').unwrap().0 {
                    "CPU" if row.request == "CPU.Usage.Total" => Some(11.0),
                    "Memory" | "Storage" => Some(22.0),
                    "Performance" if !row.request.ends_with("Low1") => Some(33.0),
                    "Network" if row.request == "Network.Download" => Some(22.0),
                    "GPU" if gpus.is_empty() => None,
                    "GPU" if row.request.ends_with("@*") => {
                        assert!(v == Some(44.0) || v == Some(55.0), "{name}: {row:?}");
                        continue;
                    }
                    "GPU"
                        if ["GPU.Usage.Total", "GPU.Temperature.Core", "GPU.Memory.Used"]
                            .contains(&row.request.as_str()) =>
                    {
                        Some(44.0)
                    }
                    // Lo que el equipo no mide queda vacío: ni cero ni prestado de otra pieza.
                    _ => None,
                };
                assert_eq!(v, expected, "{name}: {}", row.request);
            }
            r.handle(Event::Action(Action::NextPage));
        }
    }
}

#[test]
fn main_gpu_failing_or_unplugged() {
    let (big, small) = (rigs::gpu("nvidia", 5, 100), rigs::gpu("intel", 0, 100));
    big.with(|s| (s.value, s.rank) = (70.0, 16));
    small.with(|s| (s.value, s.rank) = (7.0, 1));
    let r = Rig::new(&[&small, &big]);
    until("la dedicada", || r.number("GPU.Usage.Total") == Some(70.0));
    // El driver se reinicia: la integrada no ocupa su lugar.
    big.poll_as(Behaviour::DeviceLost);
    until("aviso", || r.row("GPU.Usage.Total").sensor.is_some_and(|s| s.reading == Reading::DeviceDisconnected));
    for _ in 0..30 {
        assert_eq!(r.number("GPU.Usage.Total"), None);
        std::thread::sleep(Duration::from_millis(3));
    }
    big.poll_as(Behaviour::Normal);
    until("vuelve", || r.number("GPU.Usage.Total") == Some(70.0));
    // Desconectada de verdad (por ejemplo, una GPU externa): ya no existe y la principal es la otra.
    big.with(|s| {
        s.sensors.clear();
        s.unsupported.clear();
        s.poll = Behaviour::TopologyChanged;
    });
    until("la integrada", || r.number("GPU.Usage.Total") == Some(7.0));
}

#[test]
fn games_opening_closing_and_switching_fast() {
    let (cpu, gpu, basics, frames) =
        (rigs::cpu("amd", 8, true), rigs::gpu("nvidia", 1, 100), rigs::basics(), rigs::frames());
    let mut r = Rig::new(&[&cpu, &gpu, &basics, &frames]);
    until("datos", || r.number("Performance.FPS").is_some());
    let started = Instant::now();
    for i in 0..3000 {
        r.handle(match i % 5 {
            0 => Event::App(None),
            1 => Event::Action(Action::NextPage),
            2 => Event::Action(Action::ToggleOverlay),
            _ => app(i % 40, "juego.exe"),
        });
        if i % 100 == 0 {
            r.rows();
        }
    }
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    r.handle(app(9999, "otro.exe"));
    let v = r.controller.view();
    assert_eq!((v.visible, v.page.index, v.app.map(|a| a.pid)), (true, 0, Some(9999)), "sin restos de otros");
    until("datos otra vez", || r.number("Performance.FPS").is_some() && r.number("GPU.Usage.Total").is_some());
    for p in r.engine.providers() {
        assert_eq!((p.restarts, p.failures, p.abandoned_threads), (0, 0, 0), "{}", p.id);
    }
    for m in [&cpu, &gpu, &basics, &frames] {
        assert_eq!(m.with(|s| s.created), 1, "cambiar de juego no reinicia las fuentes");
    }
}

/// Lo que se promete en `docs/MODULOS.md`: añadir una fuente no obliga a tocar nada más.
#[test]
fn a_source_nobody_knows_reaches_the_page() {
    let id = DeviceId::new("bomba:0");
    let new =
        Mock::new("marca-futura", 10, vec![framelay_mock::sensor("Board.Flow.0", Category::Board, Unit::None, &id)]);
    new.with(|s| s.value = 3.5);
    let mut r = Rig::new(&[&new]);
    let text = "version = 1\n[global]\nsources = { \"Board.Flow.0\" = \"marca-futura\" }\n\
                pages = [{ name = \"A\", metrics = [\"Board.Flow.0\"] }]";
    r.handle(Event::Config(Box::new(Config::parse(text).unwrap())));
    until("su lectura", || r.number("Board.Flow.0") == Some(3.5));
    assert_eq!(r.engine.devices()[0].id, id);
}
