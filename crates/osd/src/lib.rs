//! Aspecto del overlay y la letra del programa. Lo usan el overlay y la vista previa de la ventana,
//! así que lo que se ve al editar es exactamente lo que sale en el juego.

mod board;
mod draw;
mod text;

pub use board::{Board, Design, Line, Part, Row, frames_scale, parts};
pub use draw::{Layout, Look, layout, paint};
pub use framelay_metrics as unit;
pub use text::{Fonts, Run};
