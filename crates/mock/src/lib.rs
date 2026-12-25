//! Proveedores simulados para probar la lógica del motor. SOLO PRUEBAS.

use framelay_metrics::*;
use framelay_provider_api::*;
use std::{
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

pub const GROUP: PollGroup = PollGroup("mock");

#[derive(Clone, Debug, PartialEq)]
pub enum Behaviour {
    Normal,
    Transient,
    DeviceLost,
    Fatal,
    Panic,
    /// Se bloquea hasta que cambia el comportamiento.
    Hang,
    Slow(Duration),
    TopologyChanged,
    /// El sensor responde, pero no hay nada que medir.
    Unavailable,
}

#[derive(Debug)]
pub struct State {
    pub poll: Behaviour,
    pub start: Behaviour,
    pub compatible: bool,
    pub value: f64,
    pub sensors: Vec<SensorDescriptor>,
    pub unsupported: Vec<SensorDescriptor>,
    /// Importancia de sus dispositivos: en una GPU, su memoria.
    pub rank: u64,
    pub created: u32,
    pub stopped: u32,
}

/// Mando a distancia del proveedor, compartido por todas sus instancias.
#[derive(Clone)]
pub struct Mock {
    id: String,
    priority: u8,
    timeout: Duration,
    shared: Arc<(Mutex<State>, Condvar)>,
}

impl Mock {
    pub fn new(id: &str, priority: u8, sensors: Vec<SensorDescriptor>) -> Self {
        let state = State {
            poll: Behaviour::Normal,
            start: Behaviour::Normal,
            compatible: true,
            value: 1.0,
            sensors,
            unsupported: vec![],
            rank: 0,
            created: 0,
            stopped: 0,
        };
        Self {
            id: id.into(),
            priority,
            timeout: Duration::from_millis(100),
            shared: Arc::new((Mutex::new(state), Condvar::new())),
        }
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let r = f(&mut self.shared.0.lock().unwrap_or_else(|e| e.into_inner()));
        self.shared.1.notify_all();
        r
    }

    pub fn poll_as(&self, b: Behaviour) {
        self.with(|s| s.poll = b);
    }

    pub fn factory(&self) -> (String, ProviderFactory) {
        let m = self.clone();
        let make = move || {
            m.with(|s| s.created += 1);
            Box::new(Instance { mock: m.clone(), idx: vec![] }) as Box<dyn Provider>
        };
        (self.id.clone(), Box::new(make))
    }

    fn act(&self, which: fn(&State) -> &Behaviour) -> Result<Behaviour, ProviderError> {
        let mut g = self.shared.0.lock().unwrap_or_else(|e| e.into_inner());
        while *which(&g) == Behaviour::Hang {
            g = self.shared.1.wait(g).unwrap_or_else(|e| e.into_inner());
        }
        let b = which(&g).clone();
        drop(g);
        match b {
            Behaviour::Transient => Err(ProviderError::Transient("simulado".into())),
            Behaviour::DeviceLost => Err(ProviderError::DeviceLost("simulado".into())),
            Behaviour::Fatal => Err(ProviderError::Fatal("simulado".into())),
            Behaviour::TopologyChanged => Err(ProviderError::TopologyChanged),
            Behaviour::Panic => panic!("pánico simulado"),
            Behaviour::Slow(d) => {
                std::thread::sleep(d);
                Ok(b)
            }
            b => Ok(b),
        }
    }
}

struct Instance {
    mock: Mock,
    idx: Vec<SensorIdx>,
}

impl Provider for Instance {
    fn info(&self) -> ProviderInfo {
        ProviderInfo {
            id: self.mock.id.clone(),
            priority: self.mock.priority,
            needs_admin: false,
            optional: None,
            groups: vec![GroupSpec::new(GROUP, 10, 5)],
            call_timeout: self.mock.timeout,
        }
    }

    fn probe(&mut self) -> Compatibility {
        if self.mock.with(|s| s.compatible) {
            Compatibility::Compatible
        } else {
            Compatibility::NotCompatible("hardware ausente (simulado)".into())
        }
    }

    fn start(&mut self) -> Result<Discovery, ProviderError> {
        self.mock.act(|s| &s.start)?;
        let mut d = Discovery::default();
        self.mock.with(|s| {
            self.idx = s.sensors.iter().map(|x| d.sensor(x.clone())).collect();
            for x in &s.unsupported {
                d.unsupported(x.clone());
            }
            for x in &s.sensors {
                if !d.devices.iter().any(|v| v.id == x.device) {
                    d.devices.push(DeviceInfo { rank: s.rank, ..device(x.category, &x.device, &self.mock.id) });
                }
            }
        });
        Ok(d)
    }

    fn poll(&mut self, _: PollGroup, out: &mut SampleSink) -> Result<(), ProviderError> {
        let b = self.mock.act(|s| &s.poll)?;
        let v = self.mock.with(|s| s.value);
        for i in &self.idx {
            match b {
                Behaviour::Unavailable => out.push(*i, Reading::SensorUnavailable),
                _ => out.number(*i, v),
            }
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.mock.with(|s| s.stopped += 1);
    }
}

fn device(category: Category, id: &DeviceId, name: &str) -> DeviceInfo {
    DeviceInfo { id: id.clone(), category, name: name.into(), vendor: None, properties: vec![], rank: 0 }
}

pub fn sensor(metric: &str, category: Category, unit: Unit, device: &DeviceId) -> SensorDescriptor {
    SensorDescriptor {
        metric: metric.into(),
        name: metric.into(),
        category,
        unit,
        value_type: ValueType::Number,
        device: device.clone(),
        group: GROUP,
    }
}

/// Equipos simulados. Los nombres describen el escenario, no datos de hardware real.
pub mod rigs {
    use super::*;

    pub fn cpu(vendor: &str, threads: usize, has_temperature: bool) -> Mock {
        let id = DeviceId::new("cpu:0");
        let mut s = vec![sensor("CPU.Usage.Total", Category::Cpu, Unit::Percent, &id)];
        s.extend((0..threads).map(|i| sensor(&format!("CPU.Usage.Thread.{i}"), Category::Cpu, Unit::Percent, &id)));
        let t = sensor("CPU.Temperature.Package", Category::Cpu, Unit::Celsius, &id);
        let m = Mock::new(&format!("mock-cpu-{vendor}"), 50, s);
        m.with(|st| if has_temperature { st.sensors.push(t) } else { st.unsupported.push(t) });
        m
    }

    pub fn gpu(vendor: &str, bus: u32, priority: u8) -> Mock {
        let id = DeviceId::pci(bus, 0, 0);
        let mut s = vec![
            sensor("GPU.Temperature.Core", Category::Gpu, Unit::Celsius, &id),
            sensor("GPU.Usage.Total", Category::Gpu, Unit::Percent, &id),
            sensor("GPU.Memory.Used", Category::Gpu, Unit::Byte, &id),
        ];
        let hot = sensor("GPU.Temperature.HotSpot", Category::Gpu, Unit::Celsius, &id);
        let has_hot = vendor == "amd";
        if has_hot {
            s.push(hot.clone());
        }
        let m = Mock::new(&format!("mock-gpu-{vendor}"), priority, s);
        if !has_hot {
            m.with(|st| st.unsupported.push(hot));
        }
        m
    }

    /// Lo que Windows da en cualquier equipo.
    pub fn basics() -> Mock {
        let one = |m: &str, c, u, d: &str| sensor(m, c, u, &DeviceId::new(d));
        let s = vec![
            one("Memory.Usage", Category::Memory, Unit::Percent, "memory"),
            one("Memory.Used", Category::Memory, Unit::Byte, "memory"),
            one("Storage.Temperature", Category::Storage, Unit::Celsius, "disk:serie-unica-1"),
            one("Storage.Temperature", Category::Storage, Unit::Celsius, "disk:serie-unica-2"),
            one("Network.Download", Category::Network, Unit::None, "net:tarjeta-unica"),
        ];
        Mock::new("mock-basics", 50, s)
    }

    pub fn frames() -> Mock {
        let id = DeviceId::new("app:target");
        let s = ["Performance.FPS", "Performance.Frametime"];
        Mock::new("mock-frames", 50, s.map(|m| sensor(m, Category::Performance, Unit::None, &id)).to_vec())
    }
}
