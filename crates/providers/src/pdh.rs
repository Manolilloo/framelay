//! Contadores de rendimiento de Windows, siempre por su nombre en inglés.

use crate::util::wide;
use framelay_provider_api::ProviderError;
use windows_sys::Win32::System::Performance::*;

/// No recorta a 100: `% Processor Performance` lo supera con la frecuencia turbo. (pdh.h)
const PDH_FMT_NOCAP100: u32 = 0x8000;

pub struct Query {
    handle: PDH_HQUERY,
    buffer: Vec<u64>, // u64 para garantizar la alineación de las estructuras
    name: String,
}

#[derive(Clone, Copy)]
pub struct Counter(PDH_HCOUNTER);

impl Query {
    pub fn open() -> Result<Self, ProviderError> {
        let mut handle = std::ptr::null_mut();
        // SAFETY: `handle` es un destino válido.
        match unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut handle) } {
            0 => Ok(Self { handle, buffer: vec![], name: String::new() }),
            e => Err(ProviderError::Fatal(format!("PdhOpenQuery {e:#x}"))),
        }
    }

    /// `None` si el contador no existe en este equipo.
    pub fn add(&mut self, path: &str) -> Option<Counter> {
        let p = wide(path);
        let mut c = std::ptr::null_mut();
        // SAFETY: consulta abierta y cadena terminada en nulo.
        (unsafe { PdhAddEnglishCounterW(self.handle, p.as_ptr(), 0, &mut c) } == 0).then_some(Counter(c))
    }

    pub fn collect(&mut self) -> Result<(), ProviderError> {
        // SAFETY: consulta abierta.
        match unsafe { PdhCollectQueryData(self.handle) } {
            0 => Ok(()),
            e => Err(ProviderError::Transient(format!("PdhCollectQueryData {e:#x}"))),
        }
    }

    /// Recorre las instancias con dato válido. Las que fallan se omiten, no valen cero.
    pub fn each(&mut self, counter: Counter, mut f: impl FnMut(&str, f64)) {
        let format = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100;
        for _ in 0..3 {
            let mut bytes = (self.buffer.len() * 8) as u32;
            let mut count = 0u32;
            let ptr = if bytes == 0 { std::ptr::null_mut() } else { self.buffer.as_mut_ptr().cast() };
            // SAFETY: `bytes` es el tamaño real del buffer.
            let r = unsafe { PdhGetFormattedCounterArrayW(counter.0, format, &mut bytes, &mut count, ptr) };
            if r == PDH_MORE_DATA {
                // Margen: los procesos cambian entre las dos llamadas.
                self.buffer.resize(bytes as usize / 8 + 256, 0);
                continue;
            }
            if r != 0 || ptr.is_null() {
                return;
            }
            // SAFETY: PDH ha escrito `count` elementos contiguos al principio del buffer.
            let items =
                unsafe { std::slice::from_raw_parts(ptr as *const PDH_FMT_COUNTERVALUE_ITEM_W, count as usize) };
            for it in items {
                if !matches!(it.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
                    continue;
                }
                self.name.clear();
                // SAFETY: nombre terminado en nulo dentro del mismo buffer.
                let units = (0..).map(|i| unsafe { *it.szName.add(i) }).take_while(|c| *c != 0);
                self.name.extend(char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')));
                // SAFETY: se pidió PDH_FMT_DOUBLE.
                f(&self.name, unsafe { it.FmtValue.Anonymous.doubleValue });
            }
            return;
        }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: cierra también sus contadores.
        unsafe { PdhCloseQuery(self.handle) };
    }
}
