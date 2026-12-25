//! Comunicación local entre el motor y quien muestre los datos: un JSON por línea en un pipe
//! con nombre. Solo puede conectarse el usuario que inició el motor, y nunca desde la red.
//!
//! Al conectar, el servidor envía `hello`. Las peticiones llevan `id` y `cmd`; la respuesta repite
//! el `id`. Con `subscribe` llegan además `state` (en cuanto cambia) y `data` (al ritmo pedido y
//! solo si hay novedades).

mod conn;
mod server;

pub use conn::{Client, Conn, Signal, Wake};
pub use server::{Handler, Server};

/// Aumenta si un cambio impide entenderse con programas anteriores.
pub const PROTOCOL: u32 = 1;
pub const PIPE: &str = r"\\.\pipe\hw-overlay-api";
