//! Registros acotados, observación del motor e informe de diagnóstico.
//! Nada sale del equipo: solo se escriben archivos locales.

mod diagnosis;
mod log;
mod observer;
mod redact;
mod report;
mod system;

pub use diagnosis::{Evidence, Finding, diagnose};
pub use log::{Entry, Level, Log};
pub use observer::{Facts, Observer};
pub use redact::Redactor;
pub use report::report;
pub use system::{ProcessUsage, Usage, UsageMeter, describe as system};
