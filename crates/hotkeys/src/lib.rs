//! Teclas globales con `RegisterHotKey`. Sin hooks de teclado: el hilo duerme hasta que
//! Windows entrega el mensaje.

mod chord;
mod manager;

pub use chord::{Chord, ChordError};
pub use manager::{Failure, Manager, Registrar, Status, WindowsRegistrar, alt_gr_character};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    ToggleOverlay,
    ShowOverlay,
    HideOverlay,
    NextProfile,
    NextPage,
    ToggleExtraMonitoring,
    ToggleGraphs,
    RestartPresentation,
}

impl Action {
    pub const ALL: [Self; 8] = [
        Self::ToggleOverlay,
        Self::ShowOverlay,
        Self::HideOverlay,
        Self::NextProfile,
        Self::NextPage,
        Self::ToggleExtraMonitoring,
        Self::ToggleGraphs,
        Self::RestartPresentation,
    ];

    pub fn description(self) -> &'static str {
        match self {
            Self::ToggleOverlay => "mostrar u ocultar el overlay",
            Self::ShowOverlay => "mostrar el overlay",
            Self::HideOverlay => "ocultar el overlay",
            Self::NextProfile => "cambiar de perfil",
            Self::NextPage => "cambiar de página",
            Self::ToggleExtraMonitoring => "monitorización adicional",
            Self::ToggleGraphs => "gráficas",
            Self::RestartPresentation => "reiniciar la presentación",
        }
    }
}
