use framelay_metrics::*;
use std::ffi::CStr;
use windows_sys::Win32::{
    Foundation::{CloseHandle, FreeLibrary, HANDLE, HMODULE, INVALID_HANDLE_VALUE},
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn from_wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]).trim().to_owned()
}

/// Biblioteca del sistema. Se busca solo en System32 para no cargar una DLL suplantada.
pub struct Library(HMODULE);

impl Library {
    pub fn system(name: &str) -> Option<Self> {
        let n = wide(name);
        // SAFETY: cadena terminada en nulo y válida durante la llamada.
        let h = unsafe { LoadLibraryExW(n.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        (!h.is_null()).then_some(Self(h))
    }

    #[cfg(test)]
    pub fn for_test(path: &str) -> Self {
        // SAFETY: cadena terminada en nulo; solo la usan las pruebas, con una DLL propia.
        let h = unsafe { LoadLibraryExW(wide(path).as_ptr(), std::ptr::null_mut(), 0) };
        assert!(!h.is_null(), "no se carga {path}");
        Self(h)
    }

    /// # Safety
    /// `T` debe ser un puntero a función con la firma exacta del símbolo, y no puede
    /// usarse después de soltar la biblioteca.
    pub unsafe fn get<T: Copy>(&self, name: &CStr) -> Option<T> {
        const { assert!(size_of::<T>() == size_of::<usize>()) };
        // SAFETY: módulo cargado mientras viva `self`.
        let p = unsafe { GetProcAddress(self.0, name.as_ptr().cast()) }?;
        // SAFETY: mismo tamaño comprobado; la firma la garantiza quien llama.
        Some(unsafe { std::mem::transmute_copy(&p) })
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: identificador obtenido de LoadLibraryExW y liberado una sola vez.
        unsafe { FreeLibrary(self.0) };
    }
}

pub struct Handle(pub HANDLE);

impl Handle {
    pub fn valid(h: HANDLE) -> Option<Self> {
        (!h.is_null() && h != INVALID_HANDLE_VALUE).then_some(Self(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: identificador propio y válido.
        unsafe { CloseHandle(self.0) };
    }
}

/// El consumo de la tarjeta entera y el del chip no son comparables: el nombre lo aclara.
pub fn power_name(whole_board: bool) -> &'static str {
    if whole_board { "Consumo" } else { "Consumo (solo el chip)" }
}

/// Construye descriptores de un dispositivo sin repetir campos.
pub struct Describe<'a> {
    pub device: &'a DeviceId,
    pub category: Category,
    pub group: PollGroup,
}

impl Describe<'_> {
    pub fn typed(
        &self,
        metric: impl Into<String>,
        name: impl Into<String>,
        unit: Unit,
        t: ValueType,
    ) -> SensorDescriptor {
        SensorDescriptor {
            metric: metric.into(),
            name: name.into(),
            category: self.category,
            unit,
            value_type: t,
            device: self.device.clone(),
            group: self.group,
        }
    }

    pub fn number(&self, metric: impl Into<String>, name: impl Into<String>, unit: Unit) -> SensorDescriptor {
        self.typed(metric, name, unit, ValueType::Number)
    }
}
