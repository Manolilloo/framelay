//! API interna para el overlay y la futura interfaz. No contiene nada de presentación.

use crate::{Runtime, Settings, State, Visibility, Watch, resolve, visibility};
use framelay_config::Selector;
use framelay_engine::Engine;
use framelay_hotkeys::Action;
use framelay_ipc::Handler;
use framelay_metrics::DeviceId;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub type MakeReport = Box<dyn Fn() -> Value + Send + Sync>;

/// De dónde sale el estado. En las pruebas no se usan ni teclas ni ventanas reales.
pub trait Control: Send + Sync + 'static {
    fn state(&self) -> State;
    fn revision(&self) -> u64;
    fn act(&self, a: Action);
    /// La configuración ha cambiado.
    fn reload(&self);
    /// Métricas que un programa quiere al día, o ninguna.
    fn watch(&self, client: u64, w: Option<Watch>);
}

impl Control for Runtime {
    fn state(&self) -> State {
        Runtime::state(self)
    }
    fn revision(&self) -> u64 {
        Runtime::revision(self)
    }
    fn act(&self, a: Action) {
        Runtime::act(self, a);
    }
    fn reload(&self) {
        Runtime::reload(self);
    }
    fn watch(&self, client: u64, w: Option<Watch>) {
        Runtime::watch(self, client, w);
    }
}

/// Lo que cuenta de sí mismo el programa que dibuja.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OverlayStatus {
    /// Técnica de dibujo en uso.
    pub renderer: String,
    pub shown: bool,
    /// Por qué no se ve o se ha movido a otro monitor.
    pub reason: Option<String>,
    /// Último fallo de dibujo.
    pub error: Option<String>,
    /// Ancho, alto y escala en % del monitor.
    pub monitor: Option<[u32; 3]>,
}

/// Informa cada pocos segundos: si calla más que esto, se ha cerrado.
const OVERLAY_SILENCE: Duration = Duration::from_secs(12);

/// Errores de dibujo a la espera de anotarse.
const PENDING_ERRORS: usize = 16;

#[derive(Default)]
struct Heard {
    last: Option<(Instant, OverlayStatus)>,
    /// Un fallo puede arreglarse antes de que nadie mire: se guarda hasta que se recoja.
    errors: Vec<String>,
}

#[derive(Clone, Default)]
pub struct OverlaySlot(Arc<Mutex<Heard>>);

impl OverlaySlot {
    fn set(&self, mut s: OverlayStatus) {
        let cut = |t: &mut String| *t = t.chars().take(300).collect();
        cut(&mut s.renderer);
        s.reason.iter_mut().chain(&mut s.error).for_each(cut);
        let mut h = self.lock();
        let known = h.last.as_ref().and_then(|l| l.1.error.as_ref());
        if let Some(e) = s.error.as_ref().filter(|e| known != Some(*e))
            && h.errors.len() < PENDING_ERRORS
        {
            let e = e.clone();
            h.errors.push(e);
        }
        h.last = Some((Instant::now(), s));
    }

    fn lock(&self) -> MutexGuard<'_, Heard> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Errores de dibujo desde la última llamada.
    pub fn take_errors(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().errors)
    }

    pub fn get(&self) -> Option<OverlayStatus> {
        let h = self.lock();
        h.last.as_ref().filter(|(at, _)| at.elapsed() < OVERLAY_SILENCE).map(|(_, s)| s.clone())
    }
}

/// Permisos, temperatura del procesador y actualizaciones. Lo escribe quien abre el motor; aquí solo
/// se transmite, junto al resto del estado.
#[derive(Clone, Default)]
pub struct SetupSlot(Arc<Mutex<(u64, Value)>>, Arc<AtomicBool>);

impl SetupSlot {
    fn lock(&self) -> MutexGuard<'_, (u64, Value)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Devuelve si ha cambiado algo.
    pub fn set(&self, v: Value) -> bool {
        let mut s = self.lock();
        let new = s.1 != v;
        if new {
            *s = (s.0 + 1, v);
        }
        new
    }

    /// ¿Ha pedido alguien buscar o instalar la versión nueva desde la última vez?
    pub fn asked_to_update(&self) -> bool {
        self.1.swap(false, Ordering::Relaxed)
    }
}

pub struct Api<C> {
    pub overlay: OverlaySlot,
    pub setup: SetupSlot,
    pub engine: Arc<Engine>,
    pub control: Arc<C>,
    pub report: MakeReport,
    pub settings: Settings,
    /// Alguien ha pedido cerrar el motor. Lo hace quien lo abrió.
    pub quit: Arc<AtomicBool>,
}

fn to_json(v: impl serde::Serialize) -> Value {
    serde_json::to_value(v).unwrap_or_default()
}

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, String> {
    T::deserialize(&args[name]).map_err(|_| format!("falta «{name}» o no es válido"))
}

impl<C: Control> Handler for Api<C> {
    fn state_revision(&self) -> u64 {
        // Las dos cuentas solo crecen: la suma cambia con cualquiera.
        self.control.revision() + self.setup.lock().0
    }

    fn data_revision(&self) -> u64 {
        self.engine.revision()
    }

    fn state(&self) -> Value {
        let mut v = to_json(self.control.state());
        v["setup"] = self.setup.lock().1.clone();
        v
    }

    /// Las líneas de la página activa, ya resueltas y en orden. Vacías si está oculto.
    fn data(&self) -> Value {
        let v = self.control.state().view;
        if !v.visible {
            return json!({ "rows": [], "graphs": [], "visibility": Visibility::Unknown });
        }
        let (sensors, devices) = (self.engine.snapshot(), self.engine.devices());
        let graphs = if v.graphs { v.graph_metrics.as_slice() } else { &[] };
        json!({
            "rows": resolve(&v.page.metrics, &sensors, &devices),
            "graphs": resolve(graphs, &sensors, &devices),
            "visibility": visibility(&sensors),
        })
    }

    fn gone(&self, client: u64) {
        self.control.watch(client, None);
    }

    fn call(&self, client: u64, cmd: &str, args: &Value) -> Result<Value, String> {
        let e = &self.engine;
        Ok(match cmd {
            "state" => self.state(),
            "data" => self.data(),
            "devices" => to_json(e.devices()),
            "providers" => to_json(e.providers()),
            "sensors" if args["all"] == true => to_json(e.all_sensors()),
            "sensors" => to_json(e.snapshot()),
            // Pide que se consulten esas métricas mientras siga conectado, y las devuelve. Repetirla
            // solo las lee.
            "watch" => {
                let metrics: Vec<String> = arg(args, "metrics")?;
                let wrong = |m: &String| Selector::parse(m).ok_or(format!("métrica mal escrita: «{m}»"));
                let w = Watch {
                    metrics: metrics.iter().map(wrong).collect::<Result<_, _>>()?,
                    period: match &args["period_ms"] {
                        Value::Null => None,
                        _ => Some(Duration::from_millis(arg::<u64>(args, "period_ms")?.clamp(100, 60_000))),
                    },
                };
                self.control.watch(client, Some(w).filter(|w| !w.metrics.is_empty()));
                to_json(resolve(&metrics, &e.snapshot(), &e.devices()))
            }
            "config" => self.settings.read().map_err(|e| e.to_string())?,
            "edit" => {
                let saved = self.settings.edit(args)?;
                if saved {
                    self.control.reload();
                }
                json!({ "saved": saved })
            }
            // Puntos [antigüedad en ms, valor], para las gráficas, y sus estadísticas.
            "history" => {
                let (device, metric) = (DeviceId(arg(args, "device")?), arg::<String>(args, "metric")?);
                let window = Duration::from_millis(arg(args, "window_ms")?);
                let s = e.snapshot().into_iter().find(|s| s.sensor.device == device && s.sensor.metric == metric);
                let s = s.ok_or("ese sensor no existe")?;
                let now = e.now_ms();
                json!({
                    "provider": s.provider,
                    "now_ms": now,
                    "points": e.history(&s.provider, &device, &metric, window, now),
                    "summary": e.summary(&s.provider, &device, &metric, window),
                })
            }
            // Lo mismo que las teclas: no hay ninguna orden que toque el hardware.
            "action" => {
                self.control.act(arg(args, "action")?);
                Value::Null
            }
            "overlay_status" => {
                self.overlay.set(OverlayStatus::deserialize(args).map_err(|e| e.to_string())?);
                Value::Null
            }
            "report" => (self.report)(),
            // Busca una versión nueva o, si ya está descargada, la instala.
            "update" => {
                self.setup.1.store(true, Ordering::Relaxed);
                Value::Null
            }
            "quit" => {
                self.quit.store(true, Ordering::Relaxed);
                Value::Null
            }
            _ => return Err(format!("orden desconocida: {cmd}")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Event};
    use framelay_config::Config;
    use std::{sync::Mutex, time::Instant};

    struct Fake(Mutex<(Controller, u64)>, Mutex<Vec<(u64, Option<Watch>)>>);

    impl Control for Fake {
        fn state(&self) -> State {
            let c = self.0.lock().unwrap();
            State { revision: c.1, view: c.0.view(), hotkeys: vec![], config_error: None, warnings: vec![] }
        }
        fn revision(&self) -> u64 {
            self.0.lock().unwrap().1
        }
        fn act(&self, a: Action) {
            let mut c = self.0.lock().unwrap();
            c.0.handle(Event::Action(a));
            c.1 += 1;
        }
        fn reload(&self) {
            self.0.lock().unwrap().1 += 1;
        }
        fn watch(&self, client: u64, w: Option<Watch>) {
            self.1.lock().unwrap().push((client, w));
        }
    }

    #[test]
    fn whole_api_with_a_simulated_gpu() {
        let text =
            "version = 1\n[global]\npages = [{ name = \"A\", metrics = [\"GPU.Usage.Total\", \"GPU.Voltage\"] }]\n";
        let gpu = framelay_mock::rigs::gpu("intel", 3, 90);
        gpu.with(|s| s.value = 42.0);
        let mut e = Engine::new(Default::default(), vec![gpu.factory()]);
        e.start();
        let end = Instant::now() + Duration::from_secs(5);
        while !e.snapshot().iter().any(|s| s.reading.is_valid()) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        let control = Arc::new(Fake(Mutex::new((Controller::new(Config::parse(text).unwrap()), 0)), Mutex::default()));
        let file = std::env::temp_dir().join(format!("framelay-api-{}.toml", std::process::id()));
        let api = Api {
            overlay: Default::default(),
            setup: Default::default(),
            engine: Arc::new(e),
            control,
            report: Box::new(|| json!("informe")),
            settings: Settings::new(file.clone()),
            quit: Arc::default(),
        };
        let d = api.data();
        assert_eq!(
            d["rows"][0]["sensor"]["value"]["number"].as_f64().or(d["rows"][0]["sensor"]["value"].as_f64()),
            Some(42.0),
            "{d:#}"
        );
        assert_eq!((&d["rows"][1]["request"], &d["rows"][1]["sensor"]), (&json!("GPU.Voltage"), &Value::Null));
        assert_eq!(d["visibility"]["status"], "unknown");
        assert_eq!(api.call(7, "devices", &Value::Null).unwrap()[0]["id"], "pci:03:00.0");
        assert_eq!(api.call(7, "sensors", &Value::Null).unwrap().as_array().unwrap().len(), 4);
        let ask =
            |m: &str| api.call(7, "history", &json!({ "device": "pci:03:00.0", "metric": m, "window_ms": 60000 }));
        assert_eq!(ask("GPU.Usage.Total").unwrap()["points"][0][1], 42.0);
        let one = &ask("GPU.Usage.Total").unwrap()["summary"];
        assert_eq!((&one["min"], &one["max"], &one["average"]), (&json!(42.0), &json!(42.0), &json!(42.0)));
        assert!(ask("GPU.Nada").is_err());
        let rows = api.call(7, "watch", &json!({ "metrics": ["GPU.Usage.*", "GPU.Nada"], "period_ms": 5 })).unwrap();
        assert_eq!((&rows[0]["sensor"]["value"], &rows[1]["sensor"]), (&json!(42.0), &Value::Null));
        assert!(api.call(7, "watch", &json!({ "metrics": ["GPU..x"] })).unwrap_err().contains("GPU..x"));
        assert!(api.call(7, "watch", &json!({ "metrics": ["GPU.Power"], "period_ms": "ya" })).is_err());
        api.gone(7);
        let asked = std::mem::take(&mut *api.control.1.lock().unwrap());
        assert_eq!(asked[0].1.as_ref().unwrap().period, Some(Duration::from_millis(100)), "no más rápido");
        assert_eq!((asked[0].0, &asked[1]), (7, &(7, None)));
        let edit =
            |v: &str| json!({ "edits": [{ "op": "set", "profile": "Global", "key": "overlay.position", "value": v }] });
        let before = api.state_revision();
        assert!(api.call(7, "edit", &edit("centro")).is_err() && api.state_revision() == before);
        assert_eq!(api.call(7, "edit", &edit("bottom")), Ok(json!({ "saved": true })));
        assert!(api.state_revision() > before);
        let c = api.call(7, "config", &Value::Null).unwrap();
        assert_eq!(c["profiles"][0]["options"]["overlay.position"]["value"], "bottom");
        std::fs::remove_file(&file).unwrap();
        api.call(7, "quit", &Value::Null).unwrap();
        assert!(api.quit.load(Ordering::Relaxed));
        assert!(api.call(7, "history", &Value::Null).unwrap_err().contains("device"));
        assert!(api.call(7, "action", &json!({ "action": "format_disk" })).is_err());
        let before = api.state_revision();
        api.call(7, "action", &json!({ "action": "hide_overlay" })).unwrap();
        assert!(api.state_revision() > before && api.state()["visible"] == false);
        assert_eq!(api.data()["rows"], json!([]), "oculto: no se envían datos");
        assert_eq!(api.call(7, "report", &Value::Null).unwrap(), "informe");
        assert!(api.call(7, "run", &Value::Null).is_err());
        let before = api.state_revision();
        assert!(api.setup.set(json!({ "fps": "missing" })) && !api.setup.set(json!({ "fps": "missing" })));
        assert_eq!((api.state_revision(), &api.state()["setup"]["fps"]), (before + 1, &json!("missing")));
        assert!(!api.setup.asked_to_update());
        api.call(7, "update", &Value::Null).unwrap();
        assert!(api.setup.asked_to_update() && !api.setup.asked_to_update());
        assert_eq!(api.overlay.get(), None);
        assert!(api.call(7, "overlay_status", &json!({ "shown": 3 })).is_err());
        let s = json!({ "renderer": "gpu", "shown": true, "reason": "x".repeat(5000), "error": null, "monitor": [1, 2, 3] });
        api.call(7, "overlay_status", &s).unwrap();
        let got = api.overlay.get().unwrap();
        assert_eq!((got.shown, got.reason.unwrap().len(), got.monitor), (true, 300, Some([1, 2, 3])));
        for error in [Some("a"), Some("a"), None, Some("b"), None] {
            api.call(7, "overlay_status", &json!({ "renderer": "gpu", "shown": true, "error": error })).unwrap();
        }
        assert_eq!(api.overlay.take_errors(), ["a", "b"], "aunque ya estén resueltos, y sin repetir");
        assert!(api.overlay.take_errors().is_empty());
    }
}
