//! Los idiomas que entiende cada modelo.

use crate::ia::{Archivo, Paquete, TINY as PAQUETES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Idioma {
    pub codigo: &'static str,
    pub nombre: &'static str,
}

/// Los de TinyASR, por orden alfabético.
#[rustfmt::skip]
pub const TINY: &[Idioma] = &[
    Idioma { codigo: "af", nombre: "Afrikáans" },
    Idioma { codigo: "sq", nombre: "Albanés" },
    Idioma { codigo: "de", nombre: "Alemán" },
    Idioma { codigo: "am", nombre: "Amárico" },
    Idioma { codigo: "ar", nombre: "Árabe" },
    Idioma { codigo: "hy", nombre: "Armenio" },
    Idioma { codigo: "as", nombre: "Asamés" },
    Idioma { codigo: "az", nombre: "Azerí" },
    Idioma { codigo: "ba", nombre: "Baskir" },
    Idioma { codigo: "bn", nombre: "Bengalí" },
    Idioma { codigo: "be", nombre: "Bielorruso" },
    Idioma { codigo: "my", nombre: "Birmano" },
    Idioma { codigo: "bs", nombre: "Bosnio" },
    Idioma { codigo: "bg", nombre: "Búlgaro" },
    Idioma { codigo: "kn", nombre: "Canarés" },
    Idioma { codigo: "yue", nombre: "Cantonés" },
    Idioma { codigo: "cs", nombre: "Checo" },
    Idioma { codigo: "zh", nombre: "Chino" },
    Idioma { codigo: "si", nombre: "Cingalés" },
    Idioma { codigo: "ko", nombre: "Coreano" },
    Idioma { codigo: "hr", nombre: "Croata" },
    Idioma { codigo: "da", nombre: "Danés" },
    Idioma { codigo: "sk", nombre: "Eslovaco" },
    Idioma { codigo: "sl", nombre: "Esloveno" },
    Idioma { codigo: "es", nombre: "Español" },
    Idioma { codigo: "et", nombre: "Estonio" },
    Idioma { codigo: "fi", nombre: "Finés" },
    Idioma { codigo: "fr", nombre: "Francés" },
    Idioma { codigo: "ka", nombre: "Georgiano" },
    Idioma { codigo: "el", nombre: "Griego" },
    Idioma { codigo: "gu", nombre: "Guyaratí" },
    Idioma { codigo: "he", nombre: "Hebreo" },
    Idioma { codigo: "hi", nombre: "Hindi" },
    Idioma { codigo: "hu", nombre: "Húngaro" },
    Idioma { codigo: "id", nombre: "Indonesio" },
    Idioma { codigo: "en", nombre: "Inglés" },
    Idioma { codigo: "is", nombre: "Islandés" },
    Idioma { codigo: "it", nombre: "Italiano" },
    Idioma { codigo: "ja", nombre: "Japonés" },
    Idioma { codigo: "km", nombre: "Jemer" },
    Idioma { codigo: "kk", nombre: "Kazajo" },
    Idioma { codigo: "ky", nombre: "Kirguís" },
    Idioma { codigo: "ku", nombre: "Kurdo" },
    Idioma { codigo: "lo", nombre: "Lao" },
    Idioma { codigo: "lv", nombre: "Letón" },
    Idioma { codigo: "lt", nombre: "Lituano" },
    Idioma { codigo: "mk", nombre: "Macedonio" },
    Idioma { codigo: "ml", nombre: "Malabar" },
    Idioma { codigo: "ms", nombre: "Malayo" },
    Idioma { codigo: "mr", nombre: "Maratí" },
    Idioma { codigo: "mn", nombre: "Mongol" },
    Idioma { codigo: "nl", nombre: "Neerlandés" },
    Idioma { codigo: "no", nombre: "Noruego" },
    Idioma { codigo: "or", nombre: "Oriya" },
    Idioma { codigo: "pa", nombre: "Panyabí" },
    Idioma { codigo: "fa", nombre: "Persa" },
    Idioma { codigo: "pl", nombre: "Polaco" },
    Idioma { codigo: "pt", nombre: "Portugués" },
    Idioma { codigo: "ro", nombre: "Rumano" },
    Idioma { codigo: "ru", nombre: "Ruso" },
    Idioma { codigo: "sr", nombre: "Serbio" },
    Idioma { codigo: "sv", nombre: "Sueco" },
    Idioma { codigo: "th", nombre: "Tailandés" },
    Idioma { codigo: "ta", nombre: "Tamil" },
    Idioma { codigo: "tt", nombre: "Tártaro" },
    Idioma { codigo: "tg", nombre: "Tayiko" },
    Idioma { codigo: "te", nombre: "Telugu" },
    Idioma { codigo: "tr", nombre: "Turco" },
    Idioma { codigo: "tk", nombre: "Turcomano" },
    Idioma { codigo: "uk", nombre: "Ucraniano" },
    Idioma { codigo: "ur", nombre: "Urdu" },
    Idioma { codigo: "uz", nombre: "Uzbeko" },
    Idioma { codigo: "vi", nombre: "Vietnamita" },
];

/// Los de Whistle.
#[rustfmt::skip]
pub const WHISTLE: &[Idioma] = &[
    Idioma { codigo: "de", nombre: "Alemán" },
    Idioma { codigo: "es", nombre: "Español" },
    Idioma { codigo: "fr", nombre: "Francés" },
    Idioma { codigo: "en", nombre: "Inglés" },
    Idioma { codigo: "it", nombre: "Italiano" },
    Idioma { codigo: "nl", nombre: "Neerlandés" },
    Idioma { codigo: "pl", nombre: "Polaco" },
];

/// Los de VersorMT: español e inglés, y los demás por orden alfabético.
#[rustfmt::skip]
pub const VERSOR: &[Idioma] = &[
    Idioma { codigo: "es", nombre: "Español" },
    Idioma { codigo: "en", nombre: "Inglés" },
    Idioma { codigo: "de", nombre: "Alemán" },
    Idioma { codigo: "fr", nombre: "Francés" },
    Idioma { codigo: "el", nombre: "Griego" },
    Idioma { codigo: "it", nombre: "Italiano" },
    Idioma { codigo: "nl", nombre: "Neerlandés" },
    Idioma { codigo: "pl", nombre: "Polaco" },
    Idioma { codigo: "pt", nombre: "Portugués" },
    Idioma { codigo: "ro", nombre: "Rumano" },
];

/// A qué idioma se traduce: al pedido. Si no hay, o el texto ya está en él, al español; y lo
/// que ya está en español, al inglés.
pub fn destino(de: &str, pedido: Option<&str>) -> &'static str {
    let pedido = VERSOR.iter().find(|i| Some(i.codigo) == pedido && i.codigo != de);
    pedido.map_or(if de == "es" { "en" } else { "es" }, |i| i.codigo)
}

/// El paquete de TinyASR que trae un idioma. Si está en varios, el suyo propio o el primero.
pub fn paquete_de(codigo: &str) -> Option<Paquete> {
    let codigos = |a: &'static Archivo| a.nombre.trim_end_matches(".tzf").split('-');
    let suyo = PAQUETES.iter().position(|a| codigos(a).eq([codigo]));
    let i = suyo.or_else(|| PAQUETES.iter().position(|a| codigos(a).any(|c| c == codigo)))?;
    u8::try_from(i).ok().map(Paquete::Tiny)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

    use super::*;

    fn archivo(codigo: &str) -> &'static str {
        paquete_de(codigo).unwrap().archivos().next().unwrap().nombre
    }

    #[test]
    fn cada_idioma_tiene_paquete() {
        for i in TINY {
            assert!(archivo(i.codigo).ends_with(".tzf"), "{}", i.nombre);
        }
        for c in ["es", "en", "it", "pt"] {
            assert_eq!(archivo(c), "en-es-it-pt.tzf");
        }
        assert_eq!((archivo("fr"), archivo("de")), ("fr-de.tzf", "fr-de.tzf"));
        assert_eq!((archivo("bn"), archivo("fa")), ("bn.tzf", "fa.tzf"));
        for c in ["xx", "", "tzf", "ES"] {
            assert_eq!(paquete_de(c), None, "{c}");
        }
    }

    #[test]
    fn el_destino() {
        assert_eq!((destino("en", None), destino("es", None)), ("es", "en"));
        assert_eq!(destino("en", Some("fr")), "fr");
        // Ya está en el idioma pedido.
        assert_eq!((destino("fr", Some("fr")), destino("es", Some("es"))), ("es", "en"));
        // Uno que el modelo no tiene, por ejemplo cambiado a mano en los ajustes.
        assert_eq!((destino("en", Some("xx")), destino("es", Some(""))), ("es", "en"));
        assert_eq!(VERSOR.iter().map(|i| i.codigo).collect::<HashSet<_>>().len(), 10);
        assert!(VERSOR.iter().all(|v| TINY.contains(v)));
    }

    #[test]
    fn la_lista_va_en_orden_y_sin_repetidos() {
        let llano = |i: &Idioma| i.nombre.to_lowercase().nfd().filter(|c| !is_combining_mark(*c)).collect::<String>();
        for l in [TINY, WHISTLE] {
            assert!(l.is_sorted_by_key(llano));
            assert_eq!(l.iter().map(|i| i.codigo).collect::<HashSet<_>>().len(), l.len());
        }
        assert!(WHISTLE.iter().all(|w| TINY.contains(w)));
    }
}
