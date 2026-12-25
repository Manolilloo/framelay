//! Une la configuración, la aplicación activa y las teclas con el motor.

mod api;
mod controller;
mod resolve;
mod service;
mod settings;
mod visibility;

pub use api::{Api, Control, MakeReport, OverlaySlot, OverlayStatus, SetupSlot};
pub use controller::{AppView, Controller, Event, PageView, View};
pub use framelay_process::Evidence;
pub use resolve::{Row, Watch, plan, resolve};
pub use service::{Runtime, State};
pub use settings::Settings;
pub use visibility::{Visibility, visibility};
