//! Letra Geist, incluida en el programa: no se instala nada en Windows.

use std::collections::HashMap;
use windows::{
    Win32::{Foundation::E_FAIL, Graphics::DirectWrite::*},
    core::{Interface, Result, w},
};

static GEIST: &[u8] = include_bytes!("../fonts/Geist.ttf");
/// Textos medidos que se conservan. Las cifras se repiten mucho: volver a medirlas es lo más caro.
const CACHE: usize = 700;

/// Texto medido, listo para dibujar.
#[derive(Clone)]
pub struct Run {
    pub layout: IDWriteTextLayout,
    pub w: f32,
    pub h: f32,
    /// Distancia de arriba a la línea base.
    pub base: f32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    text: Box<str>,
    size: u32,
    weight: u16,
    max: u32,
}

pub struct Fonts {
    factory: IDWriteFactory5,
    family: IDWriteFontCollection,
    figures: IDWriteTypography,
    formats: HashMap<(u32, u16), IDWriteTextFormat>,
    runs: HashMap<Key, Run>,
}

impl Fonts {
    pub fn new() -> Result<Self> {
        // SAFETY: objetos COM propios; los datos de la letra viven tanto como el programa.
        unsafe {
            let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let loader = factory.CreateInMemoryFontFileLoader()?;
            factory.RegisterFontFileLoader(&loader)?;
            let file =
                loader.CreateInMemoryFontFileReference(&factory, GEIST.as_ptr().cast(), GEIST.len() as u32, None)?;
            let set = factory.CreateFontSetBuilder()?;
            set.AddFontFile(&file)?;
            let family = factory.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?.cast()?;
            let figures = factory.CreateTypography()?;
            // Cifras de igual anchura: los números no bailan al cambiar.
            figures.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })?;
            Ok(Self { factory, family, figures, formats: HashMap::new(), runs: HashMap::new() })
        }
    }

    fn format(&mut self, size: f32, weight: u16) -> Result<IDWriteTextFormat> {
        let key = (size.to_bits(), weight);
        if let Some(f) = self.formats.get(&key) {
            return Ok(f.clone());
        }
        // SAFETY: cadenas constantes terminadas en nulo.
        let f = unsafe {
            self.factory.CreateTextFormat(
                w!("Geist"),
                &self.family,
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("es-ES"),
            )?
        };
        if self.formats.len() > 64 {
            self.formats.clear();
        }
        self.formats.insert(key, f.clone());
        Ok(f)
    }

    /// Una línea. `size`, en píxeles.
    pub fn run(&mut self, text: &str, size: f32, weight: u16) -> Result<Run> {
        self.wrapped(text, size, weight, 0.0)
    }

    /// Reparte el texto en varias líneas si no cabe en `max`. Cero: sin límite.
    pub fn wrapped(&mut self, text: &str, size: f32, weight: u16, max: f32) -> Result<Run> {
        if !size.is_finite() || size <= 0.0 {
            return Err(E_FAIL.into());
        }
        let key = Key { text: text.into(), size: size.to_bits(), weight, max: max.to_bits() };
        if let Some(r) = self.runs.get(&key) {
            return Ok(r.clone());
        }
        let format = self.format(size, weight)?;
        let t: Vec<u16> = text.encode_utf16().collect();
        let (mut m, mut line, mut n) = (DWRITE_TEXT_METRICS::default(), [DWRITE_LINE_METRICS::default()], 0);
        // SAFETY: textos y estructuras vivos durante las llamadas.
        let run = unsafe {
            let l = self.factory.CreateTextLayout(&t, &format, if max > 0.0 { max } else { 1e5 }, 1e5)?;
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: t.len() as u32 };
            l.SetTypography(&self.figures, all)?;
            if max <= 0.0 {
                l.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            }
            // Las cifras grandes van más juntas, como en un titular.
            let tight = if size >= 60.0 {
                -0.055
            } else if size >= 28.0 {
                -0.04
            } else {
                0.0
            };
            if tight != 0.0 {
                l.cast::<IDWriteTextLayout1>()?.SetCharacterSpacing(0.0, size * tight, 0.0, all)?;
            }
            l.GetMetrics(&mut m)?;
            // Con varias líneas avisa de que no caben en la lista, pero rellena la primera.
            let _ = l.GetLineMetrics(Some(&mut line), &mut n);
            let base = if n == 1 { line[0].baseline } else { size };
            Run { layout: l, w: m.widthIncludingTrailingWhitespace, h: m.height, base }
        };
        if self.runs.len() >= CACHE {
            self.runs.clear();
        }
        self.runs.insert(key, run.clone());
        Ok(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_included_font_is_used_with_its_weights_and_fixed_width_figures() {
        let mut f = Fonts::new().unwrap();
        let (mut i, mut there) = (0, false.into());
        // SAFETY: variables locales.
        unsafe { f.family.FindFamilyName(w!("Geist"), &mut i, &mut there).unwrap() };
        assert!(there.as_bool());
        let mut w = |t: &str, k| f.run(t, 40.0, k).unwrap().w;
        assert_eq!(w("111", 500), w("888", 500));
        assert!(w("Nocturno", 700) > w("Nocturno", 400), "cada grosor es distinto");
        assert!(f.run("x", f32::NAN, 400).is_err());
        let (one, two) =
            (f.run("dos palabras", 16.0, 400).unwrap(), f.wrapped("dos palabras", 16.0, 400, 60.0).unwrap());
        assert!(two.h > one.h * 1.5 && two.w < one.w);
    }
}
