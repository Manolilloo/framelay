//! Fuentes de telemetría reales para Windows. Ninguna necesita administrador.

mod adlx;
mod cpu;
mod d3dkmt;
mod gpu_counters;
mod igcl;
pub mod lhm;
mod network;
mod nvml;
mod pdh;
mod presentmon;
mod smbios;
mod storage;
mod system;
mod util;

use framelay_provider_api::{Provider, ProviderFactory};
use std::path::PathBuf;

pub use presentmon::Target;

#[derive(Clone, Debug)]
pub struct Options {
    /// Ejecutable de PresentMon. Sin él no hay estadísticas de fotogramas.
    pub presentmon: Option<PathBuf>,
    pub target: Target,
    /// Auxiliar opcional para temperatura de CPU y sensores de la placa. Se pregunta cada vez: se
    /// puede instalar con el motor en marcha.
    pub sensors_helper: fn() -> Option<PathBuf>,
    /// Pide a Windows que lo abra. Devuelve si está instalado para eso.
    pub wake_helper: fn() -> bool,
    /// Mide el tiempo de GPU por fotograma. Puede causar un tirón único al arrancar.
    pub track_gpu_time: bool,
}

pub fn all(opt: Options) -> Vec<(String, ProviderFactory)> {
    fn f<P: Provider + 'static>(id: &str, make: impl Fn() -> P + Send + Sync + 'static) -> (String, ProviderFactory) {
        (id.into(), Box::new(move || Box::new(make())))
    }
    vec![
        f(cpu::ID, cpu::Cpu::default),
        f(system::ID, system::System::default),
        f(storage::ID, storage::Storage::default),
        f(network::ID, network::Network::default),
        f(nvml::ID, nvml::Nvml::default),
        f(adlx::ID, adlx::Adlx::default),
        f(igcl::ID, igcl::Igcl::default),
        f(d3dkmt::ID, d3dkmt::D3dkmt::default),
        f(gpu_counters::ID, gpu_counters::GpuCounters::default),
        f(lhm::ID, move || lhm::Lhm::new(opt.sensors_helper, opt.wake_helper)),
        f(presentmon::ID, move || {
            presentmon::PresentMon::new(opt.presentmon.clone(), opt.target.clone(), opt.track_gpu_time)
        }),
    ]
}
