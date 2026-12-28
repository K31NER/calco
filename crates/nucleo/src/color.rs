//! El color de Calco, y cómo hacer que se lea sobre cada fondo.
//!
//! Los colores son `0xRRGGBB`.

use serde::{Deserialize, Serialize};

/// El del icono.
pub const MARCA: u32 = 0xe4572e;
/// Lo más claro que lleva detrás en el tema oscuro, y lo más oscuro en el claro.
const FONDO_OSCURO: u32 = 0x3a3b3f;
const FONDO_CLARO: u32 = 0xececed;
const MINIMO: f32 = 4.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Color {
    #[default]
    Calco,
    /// El de acento de Windows.
    Windows,
    Otro(u32),
}

impl Color {
    /// El acento para el tema oscuro y para el claro. `windows` es el que tenga Windows.
    pub fn acentos(self, windows: Option<u32>) -> (u32, u32) {
        match self.elegido(windows) {
            // Los de siempre, elegidos a mano: el del tema oscuro se queda en 4,0 y no se toca.
            MARCA => (0xea7c5c, 0xb64625),
            c => (legible(c, FONDO_OSCURO), legible(c, FONDO_CLARO)),
        }
    }

    /// Tal como se eligió, sin aclarar ni oscurecer.
    pub fn elegido(self, windows: Option<u32>) -> u32 {
        match self {
            Color::Calco => MARCA,
            Color::Windows => windows.unwrap_or(MARCA),
            Color::Otro(c) => c & 0xffffff,
        }
    }
}

fn partes(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|b| (c >> b & 0xff) as f32)
}

fn luz(c: u32) -> f32 {
    let lineal = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    let [r, g, b] = partes(c).map(|x| lineal(x / 255.0));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// De 1 (iguales) a 21, como lo define WCAG.
pub fn contraste(a: u32, b: u32) -> f32 {
    let (a, b) = (luz(a) + 0.05, luz(b) + 0.05);
    a.max(b) / a.min(b)
}

/// El mismo color, aclarado u oscurecido lo mínimo para que se lea sobre ese fondo.
pub fn legible(color: u32, fondo: u32) -> u32 {
    let hacia = if luz(fondo) < 0.18 { 255.0 } else { 0.0 };
    let mezcla =
        |k: u32| partes(color).iter().fold(0, |c, x| c << 8 | (x + (hacia - x) * k as f32 / 100.0).round() as u32);
    (0..100).map(mezcla).find(|c| contraste(*c, fondo) >= MINIMO).unwrap_or_else(|| mezcla(100))
}

/// Seis cifras, con almohadilla o sin ella.
pub fn leer_color(t: &str) -> Option<u32> {
    let t = t.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    let vale = t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit());
    vale.then(|| u32::from_str_radix(t, 16).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_contraste_es_el_de_la_norma() {
        assert!((contraste(0xffffff, 0x000000) - 21.0).abs() < 0.01);
        assert_eq!(contraste(0x123456, 0x123456), 1.0);
        assert_eq!(contraste(0xe4572e, 0xffffff), contraste(0xffffff, 0xe4572e));
    }

    #[test]
    fn todos_se_leen_en_los_dos_temas() {
        // Negro, blanco, los básicos y los cuatro que vienen listos.
        for c in [
            0x000000, 0xffffff, 0xffff00, 0xff0000, 0x00ff00, 0x0000ff, 0x808080, 0xd9a21b, 0x2f9e5f, 0x8a5cd6,
            0xd64f8a, MARCA,
        ] {
            for fondo in [FONDO_OSCURO, FONDO_CLARO] {
                let l = legible(c, fondo);
                assert!(contraste(l, fondo) >= MINIMO, "{c:06x} sobre {fondo:06x}: {l:06x}");
                assert_eq!(legible(l, fondo), l, "el que ya cumple no cambia");
            }
        }
        // Cambia lo mínimo: apenas pasa del límite.
        assert!(contraste(legible(0x000000, FONDO_OSCURO), FONDO_OSCURO) < 4.75);
    }

    #[test]
    fn el_de_calco_no_cambia() {
        let siempre = (0xea7c5c, 0xb64625);
        assert_eq!(Color::Calco.acentos(Some(0x0078d4)), siempre);
        assert_eq!(Color::Windows.acentos(None), siempre, "Windows no dice cuál tiene");
        assert_eq!(Color::Windows.acentos(Some(MARCA)), siempre);
        assert_eq!(Color::Otro(MARCA).acentos(None), siempre);
        assert_eq!(Color::Windows.acentos(Some(0x00ff00)), Color::Otro(0x00ff00).acentos(None));
    }

    #[test]
    fn se_lee_el_codigo() {
        assert_eq!((leer_color("#7C3aed"), leer_color(" 7c3aed ")), (Some(0x7c3aed), Some(0x7c3aed)));
        for malo in ["", "#", "#fff", "#12345g", "+12345", "ñññ", "##12345", "#1234567"] {
            assert_eq!(leer_color(malo), None, "{malo}");
        }
    }
}
