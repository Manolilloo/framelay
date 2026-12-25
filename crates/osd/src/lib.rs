//! Aspecto del overlay y la letra del programa. Lo usan el overlay y la vista previa de la ventana,
//! así que lo que se ve al editar es exactamente lo que sale en el juego.

mod advice;
mod board;
mod design;
mod draw;
mod text;

pub use advice::{Advice, Advisor};
pub use board::{Row, Shown, frames_scale, parts};
pub use design::{
    AMBER, Design, EM, Kind, METRICS, Metric, ORANGE, PRESETS, Piece, Plot, WHITE, fills, mate, metric, total,
};
pub use draw::{Area, Feed, Keep, Layout, layout, paint, paint_piece};
pub use framelay_metrics as unit;
pub use text::{Fonts, Run};
