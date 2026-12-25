//! Convierte las métricas de un perfil en sensores concretos.

use crate::{View, visibility::PRESENT_MODE};
use framelay_config::{DeviceChoice, Effective, Selector};
use framelay_engine::{Interest, Plan, SensorSnapshot};
use framelay_metrics::{Category, DeviceId, DeviceInfo, Reading, SensorDescriptor, Value};
use std::{sync::Arc, time::Duration};

/// Métricas que otro programa quiere al día, aunque el overlay no las muestre.
#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    pub metrics: Vec<Selector>,
    /// Sin indicar, el ritmo recomendado por cada fuente.
    pub period: Option<Duration>,
}

/// Una línea del overlay. `sensor` es `None` si este equipo no tiene esa métrica.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Row {
    pub request: String,
    /// Nombre que se entiende sin contexto: «GPU uso», no «Uso».
    pub label: String,
    pub sensor: Option<SensorSnapshot>,
}

/// Dispositivo principal: la GPU con más memoria, el disco de Windows, la red con salida a Internet.
fn main_device<'a>(category: Category, sensors: &'a [SensorSnapshot], devices: &[DeviceInfo]) -> Option<&'a DeviceId> {
    let rank = |id: &DeviceId| {
        let online = sensors.iter().any(|s| {
            s.sensor.metric == "Network.Active"
                && s.sensor.device == *id
                && s.reading == Reading::Valid { value: Value::Flag(true) }
        });
        (online, devices.iter().find(|d| d.id == *id).map_or(0, |d| d.rank))
    };
    let ids = sensors.iter().filter(|s| s.sensor.category == category).map(|s| &s.sensor.device);
    // En caso de empate, siempre el mismo: el de identificador menor.
    ids.min_by_key(|id| (std::cmp::Reverse(rank(id)), *id))
}

fn label(s: &SensorDescriptor) -> String {
    let prefix = match s.category {
        Category::Gpu => "GPU",
        Category::Cpu => "CPU",
        Category::Memory => "RAM",
        Category::Storage => "Disco",
        Category::Network => "Red",
        Category::Board => "Placa",
        Category::Performance => return s.name.clone(),
    };
    let mut c = s.name.chars();
    let first = c.next().unwrap_or_default();
    // Las siglas (VRAM) conservan sus mayúsculas.
    let word = c.clone().next().is_some_and(char::is_lowercase);
    let first = if word { first.to_lowercase().to_string() } else { first.to_string() };
    format!("{prefix} {first}{}", c.as_str())
}

/// Con dos discos, «Disco temperatura» no dice cuál: se añade el nombre del dispositivo.
fn distinguish(rows: &mut [Row], devices: &[DeviceInfo]) {
    let before: Vec<_> =
        rows.iter().map(|r| (r.label.clone(), r.sensor.as_ref().map(|s| s.sensor.device.clone()))).collect();
    for r in rows.iter_mut() {
        let Some(id) = r.sensor.as_ref().map(|s| &s.sensor.device) else { continue };
        if before.iter().any(|(l, d)| *l == r.label && d.as_ref().is_some_and(|d| d != id)) {
            let name = devices.iter().find(|d| d.id == *id).map(|d| d.name.as_str()).filter(|n| !n.is_empty());
            r.label = format!("{} · {}", r.label, name.unwrap_or(&id.0));
        }
    }
}

pub fn resolve(requests: &[String], sensors: &[SensorSnapshot], devices: &[DeviceInfo]) -> Vec<Row> {
    let mut rows = vec![];
    for r in requests {
        let Some(sel) = Selector::parse(r) else { continue };
        let mut found: Vec<_> = sensors.iter().filter(|s| sel.matches_metric(&s.sensor.metric)).collect();
        match &sel.device {
            DeviceChoice::All => {}
            DeviceChoice::Id(id) => found.retain(|s| s.sensor.device.0 == *id),
            // Si el principal no tiene la métrica no se toma de otro: parecería suya.
            DeviceChoice::Main => {
                let main = found.first().and_then(|s| main_device(s.sensor.category, sensors, devices));
                found.retain(|s| Some(&s.sensor.device) == main);
            }
        }
        // «Thread.10» va después de «Thread.2».
        found.sort_by_key(|s| (&s.sensor.device, s.sensor.metric.len(), &s.sensor.metric));
        if found.is_empty() {
            rows.push(Row { request: r.clone(), label: r.clone(), sensor: None });
        }
        rows.extend(found.into_iter().map(|s| Row {
            request: r.clone(),
            label: label(&s.sensor),
            sensor: Some(s.clone()),
        }));
    }
    distinguish(&mut rows, devices);
    rows
}

fn hit(s: &Selector, d: &SensorDescriptor) -> bool {
    s.matches_metric(&d.metric) && !matches!(&s.device, DeviceChoice::Id(id) if *id != d.device.0)
}

/// Qué debe consultar el motor: lo que se ve, lo que piden otros programas, o todo con la
/// monitorización adicional.
pub fn plan(v: &View, e: &Effective, watches: Vec<Watch>) -> Plan {
    let shown = v.visible.then_some(&v.page.metrics).into_iter().flatten();
    let graphs = (v.visible && v.graphs).then_some(&v.graph_metrics).into_iter().flatten();
    // Con un juego activo hay que saber si el overlay se verá, aunque la página no muestre FPS.
    let game = v.visible && v.app.as_ref().is_some_and(|a| a.game.is_some());
    let mode = game.then_some(PRESENT_MODE);
    let wanted: Vec<Selector> =
        shown.chain(graphs).map(String::as_str).chain(mode).filter_map(Selector::parse).collect();
    let (everything, period, categories) = (v.extra_monitoring, e.period, e.category_periods.clone());
    Arc::new(move |d: &SensorDescriptor| {
        let mut all = vec![];
        if everything || wanted.iter().any(|s| hit(s, d)) {
            all.push(categories.get(&d.category).copied().or(period));
        }
        all.extend(watches.iter().filter(|w| w.metrics.iter().any(|s| hit(s, d))).map(|w| w.period));
        match (all.iter().flatten().min(), all.contains(&None)) {
            _ if all.is_empty() => Interest::Skip,
            (None, _) => Interest::Default,
            (Some(p), false) => Interest::Every(*p),
            // Alguien espera el ritmo recomendado: no debe ir más lento por culpa de otro.
            (Some(p), true) => Interest::Faster(*p),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Event};
    use framelay_config::Config;
    use framelay_hotkeys::Action;
    use framelay_metrics::{PollGroup, Unit, ValueType};
    use std::time::Duration;

    fn desc(metric: &str, category: Category, device: &str) -> SensorDescriptor {
        SensorDescriptor {
            metric: metric.into(),
            name: metric.into(),
            category,
            unit: Unit::None,
            value_type: ValueType::Number,
            device: DeviceId::new(device),
            group: PollGroup("g"),
        }
    }

    fn snap(metric: &str, category: Category, device: &str, reading: Reading) -> SensorSnapshot {
        let sensor = Arc::new(desc(metric, category, device));
        SensorSnapshot { sensor, provider: "p".into(), reading, at_ms: None, period_ms: 1000 }
    }

    fn device(id: &str, category: Category, rank: u64) -> DeviceInfo {
        DeviceInfo { id: DeviceId::new(id), category, name: id.into(), vendor: None, properties: vec![], rank }
    }

    fn ids(rows: &[Row]) -> Vec<String> {
        let id =
            |r: &Row| r.sensor.as_ref().map_or("—".into(), |s| format!("{}@{}", s.sensor.metric, s.sensor.device.0));
        rows.iter().map(id).collect()
    }

    #[test]
    fn main_device_is_never_replaced_by_another() {
        let n = Reading::number(1.0);
        let s = [
            snap("GPU.Temperature.Core", Category::Gpu, "a-integrada", n.clone()),
            snap("GPU.Temperature.Core", Category::Gpu, "b-dedicada", Reading::TemporaryFailure),
            snap("GPU.Voltage", Category::Gpu, "a-integrada", n.clone()),
        ];
        let d = [device("a-integrada", Category::Gpu, 1), device("b-dedicada", Category::Gpu, 16)];
        let get = |r: &str| ids(&resolve(&[r.into()], &s, &d));
        assert_eq!(get("GPU.Temperature.Core"), ["GPU.Temperature.Core@b-dedicada"]);
        assert_eq!(get("GPU.Voltage"), ["—"], "el voltaje de la integrada no se atribuye a la principal");
        assert_eq!(get("GPU.Temperature.Core@*").len(), 2);
        assert_eq!(get("GPU.Voltage@a-integrada"), ["GPU.Voltage@a-integrada"]);
        assert_eq!(get("No.Existe"), ["—"]);
    }

    #[test]
    fn labels_are_understood_without_context() {
        let mut s = vec![];
        for (cat, dev, name) in [
            (Category::Gpu, "a", "Uso"),
            (Category::Gpu, "a", "VRAM utilizada"),
            (Category::Cpu, "cpu:0", "Uso"),
            (Category::Performance, "app", "FPS"),
            (Category::Storage, "d1", "Temperatura"),
            (Category::Storage, "d2", "Temperatura"),
        ] {
            let mut d = desc(&format!("M.{}", s.len()), cat, dev);
            d.name = name.into();
            let reading = Reading::number(1.0);
            s.push(SensorSnapshot { sensor: Arc::new(d), provider: "p".into(), reading, at_ms: None, period_ms: 1 });
        }
        let ask: Vec<_> = (0..6).map(|i| format!("M.{i}@*")).chain(["No.Existe".into()]).collect();
        let r = resolve(&ask, &s, &[device("d1", Category::Storage, 0)]);
        let l: Vec<_> = r.iter().map(|r| r.label.as_str()).collect();
        let disks = ["Disco temperatura · d1", "Disco temperatura · d2"];
        assert_eq!(l, ["GPU uso", "GPU VRAM utilizada", "CPU uso", "FPS", disks[0], disks[1], "No.Existe"]);
    }

    #[test]
    fn network_uses_the_connected_adapter_and_ties_are_stable() {
        let s = |on: &str| {
            ["a", "b"]
                .map(|d| snap("Network.Active", Category::Network, d, Reading::flag(d == on)))
                .into_iter()
                .chain(["a", "b"].map(|d| snap("Network.Upload", Category::Network, d, Reading::number(0.0))))
                .collect::<Vec<_>>()
        };
        let get = |on| ids(&resolve(&["Network.Upload".into()], &s(on), &[]));
        assert_eq!(get("b"), ["Network.Upload@b"]);
        assert_eq!(get("ninguno"), ["Network.Upload@a"]);
    }

    #[test]
    fn families_are_in_numeric_order_and_requests_keep_theirs() {
        let mut s: Vec<_> = [10, 2, 1]
            .map(|i| snap(&format!("CPU.Usage.Thread.{i}"), Category::Cpu, "cpu:0", Reading::number(0.0)))
            .to_vec();
        s.push(snap("CPU.Usage.Total", Category::Cpu, "cpu:0", Reading::number(0.0)));
        let r = resolve(&["CPU.Usage.Thread.*".into(), "CPU.Usage.Total".into()], &s, &[]);
        let names: Vec<_> = r.iter().map(|r| r.sensor.as_ref().unwrap().sensor.metric.clone()).collect();
        assert_eq!(names, ["CPU.Usage.Thread.1", "CPU.Usage.Thread.2", "CPU.Usage.Thread.10", "CPU.Usage.Total"]);
    }

    #[test]
    fn only_what_is_shown_is_polled() {
        let text = r#"
version = 1
[global]
refresh_ms = 1000
refresh = { gpu = 250 }
pages = [{ name = "A", metrics = ["GPU.Power", "Storage.Temperature@disk:1"] }]
"#;
        let mut c = Controller::new(Config::parse(text).unwrap());
        let ask = |c: &Controller, m: &str, cat, dev: &str| plan(&c.view(), c.effective(), vec![])(&desc(m, cat, dev));
        assert_eq!(ask(&c, "GPU.Power", Category::Gpu, "x"), Interest::Every(Duration::from_millis(250)));
        assert_eq!(
            ask(&c, "Storage.Temperature", Category::Storage, "disk:1"),
            Interest::Every(Duration::from_secs(1))
        );
        assert_eq!(ask(&c, "Storage.Temperature", Category::Storage, "disk:2"), Interest::Skip);
        assert_eq!(ask(&c, "Performance.Frametime", Category::Performance, "x"), Interest::Skip);
        c.handle(Event::Action(Action::ToggleGraphs));
        assert_ne!(ask(&c, "Performance.Frametime", Category::Performance, "x"), Interest::Skip);
        c.handle(Event::Action(Action::HideOverlay));
        assert_eq!(ask(&c, "GPU.Power", Category::Gpu, "x"), Interest::Skip, "oculto: no se consulta nada");
        c.handle(Event::Action(Action::ToggleExtraMonitoring));
        assert_ne!(ask(&c, "CPU.Clock.Active", Category::Cpu, "x"), Interest::Skip);
    }
}
