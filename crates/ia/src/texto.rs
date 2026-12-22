//! Idioma y división de textos.

use whatlang::{Detector, Lang};

const CONOCIDOS: [Lang; 10] =
    [Lang::Spa, Lang::Eng, Lang::Fra, Lang::Deu, Lang::Ita, Lang::Por, Lang::Nld, Lang::Pol, Lang::Ron, Lang::Ell];

/// El idioma, en dos letras. Con textos cortos solo duda entre español e inglés.
pub fn idioma(t: &str) -> &'static str {
    let todos = Detector::with_allowlist(CONOCIDOS.to_vec()).detect(t);
    let l = match todos {
        Some(i) if i.is_reliable() => i.lang(),
        _ => corto(t),
    };
    match l {
        Lang::Spa => "es",
        Lang::Fra => "fr",
        Lang::Deu => "de",
        Lang::Ita => "it",
        Lang::Por => "pt",
        Lang::Nld => "nl",
        Lang::Pol => "pl",
        Lang::Ron => "ro",
        Lang::Ell => "el",
        _ => "en",
    }
}

/// Español o inglés, por sus palabras más corrientes: con pocas letras acierta más.
fn corto(t: &str) -> Lang {
    #[rustfmt::skip]
    const ES: [&str; 57] = [
        "el", "la", "los", "las", "un", "una", "unos", "de", "del", "al", "que", "y", "en", "es", "son", "por", "para",
        "con", "sin", "se", "su", "sus", "mi", "tu", "lo", "le", "les", "te", "me", "nos", "está", "este", "esta",
        "esto", "como", "más", "pero", "hola", "gracias", "hasta", "buenos", "buenas", "días", "mañana", "hoy", "ya",
        "muy", "ver", "si", "qué", "cómo", "cuándo", "dónde", "guardar", "cambios", "archivo", "favor",
    ];
    #[rustfmt::skip]
    const EN: [&str; 61] = [
        "the", "a", "an", "of", "to", "and", "in", "is", "are", "was", "for", "with", "on", "at", "it", "its", "this",
        "that", "you", "your", "my", "we", "i", "he", "she", "they", "be", "do", "does", "not", "have", "has", "will",
        "can", "from", "by", "or", "as", "if", "how", "what", "when", "where", "hello", "hi", "thanks", "thank", "see",
        "please", "good", "morning", "tomorrow", "today", "save", "changes", "file", "new", "all", "out", "up", "review",
    ];
    if t.contains(['ñ', '¿', '¡', 'á', 'é', 'í', 'ó', 'ú', 'Ñ', 'Á', 'É', 'Í', 'Ó', 'Ú']) {
        return Lang::Spa;
    }
    let (mut es, mut en) = (0, 0);
    for p in t.to_lowercase().split(|c: char| !c.is_alphanumeric()) {
        es += u32::from(ES.contains(&p));
        en += u32::from(EN.contains(&p));
    }
    match es.cmp(&en) {
        std::cmp::Ordering::Greater => Lang::Spa,
        std::cmp::Ordering::Less => Lang::Eng,
        // Ninguna pista: casi siempre se copia para entenderlo.
        std::cmp::Ordering::Equal => {
            let dos = Detector::with_allowlist(vec![Lang::Spa, Lang::Eng]).detect(t);
            dos.filter(|i| i.is_reliable()).map_or(Lang::Eng, |i| i.lang())
        }
    }
}

/// Parte un renglón en frases de hasta `max` letras. Juntas dan el renglón, salvo espacios.
pub fn frases(t: &str, max: usize) -> Vec<&str> {
    let mut v = Vec::new();
    let mut resto = t.trim();
    while !resto.is_empty() {
        let corte = fin_de_frase(resto).filter(|&i| resto[..i].chars().count() <= max).unwrap_or_else(|| {
            match resto.char_indices().nth(max) {
                None => resto.len(),
                // Una frase larguísima: por la última coma o el último espacio que quepan.
                Some((tope, _)) => {
                    let cabe = &resto[..tope];
                    let coma = cabe.rfind([',', ';', ':']).map(|i| i + 1).filter(|&i| i > tope / 2);
                    coma.or_else(|| cabe.rfind(char::is_whitespace)).filter(|&i| i > 0).unwrap_or(tope)
                }
            }
        });
        let (una, luego) = resto.split_at(corte);
        v.push(una.trim());
        resto = luego.trim_start();
    }
    v
}

const ABREVIATURAS: [&str; 16] =
    ["sr", "sra", "dr", "dra", "ud", "uds", "etc", "ej", "pág", "núm", "mr", "mrs", "ms", "vs", "e.g", "i.e"];

/// Dónde acaba la primera frase: tras un punto seguido de espacio que no sea de abreviatura.
fn fin_de_frase(t: &str) -> Option<usize> {
    for (i, c) in t.char_indices() {
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        let fin = i + c.len_utf8();
        let sigue = &t[fin..];
        if !sigue.is_empty() && !sigue.starts_with(char::is_whitespace) {
            continue;
        }
        let palabra = t[..i].rsplit(|c: char| c.is_whitespace() || c == '(').next().unwrap_or_default();
        let corta = palabra.chars().count() == 1 && palabra.chars().all(char::is_alphabetic);
        if c == '.' && (corta || ABREVIATURAS.contains(&palabra.to_lowercase().as_str())) && !sigue.is_empty() {
            continue;
        }
        return Some(fin);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconoce_el_idioma() {
        for (t, es) in [
            ("La reunión con el equipo es el jueves a las diez.", "es"),
            ("The meeting has been moved to Thursday at ten in the morning.", "en"),
            ("Buenos días", "es"),
            ("Please review it", "en"),
            ("See you tomorrow!", "en"),
            ("Save changes", "en"),
            ("Guardar cambios", "es"),
            ("Hasta luego", "es"),
            ("Settings", "en"),
            ("Shopping list:", "en"),
            ("Das Treffen mit der Mannschaft wurde auf Donnerstag verschoben.", "de"),
            ("La réunion avec l'équipe a été déplacée à jeudi matin, merci de votre patience.", "fr"),
        ] {
            assert_eq!(idioma(t), es, "{t}");
        }
    }

    #[test]
    fn parte_en_frases() {
        assert_eq!(frases("Hola, Sr. Pérez. ¿Cómo está?  Bien.", 100), ["Hola, Sr. Pérez.", "¿Cómo está?", "Bien."]);
        assert_eq!(frases("Usa la versión 1.2.3 de node.js ya", 100), ["Usa la versión 1.2.3 de node.js ya"]);
        assert_eq!(frases("uno dos tres cuatro", 9), ["uno dos", "tres", "cuatro"]);
        assert_eq!(frases("ñññññ", 2), ["ññ", "ññ", "ñ"]);
        assert!(frases("  ", 5).is_empty());
    }
}
