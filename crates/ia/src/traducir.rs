//! Traducción con VersorMT-EU10.

use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use calco_nucleo::idiomas;
use half::f16;
use ort::{
    session::{Session, SessionInputValue},
    value::{DynValue, Tensor},
};
use tokenizers::Tokenizer;

use crate::{sesion, texto};

pub struct Versor {
    lee: Session,
    escribe: Session,
    palabras: Tokenizer,
}

/// En el orden que espera el modelo.
const IDIOMAS: [&str; 10] = ["de", "el", "en", "es", "fr", "it", "nl", "pl", "pt", "ro"];
/// Más largo pierde calidad: se traduce por frases.
const MAX_LETRAS: usize = 400;
const MAX_FICHAS: usize = 512;

impl Versor {
    pub fn abrir(dir: &Path) -> Result<Versor> {
        Ok(Versor {
            lee: sesion(&dir.join("encoder_q4f16.onnx"))?,
            escribe: sesion(&dir.join("decoder_q4f16.onnx"))?,
            palabras: Tokenizer::from_file(dir.join("tokenizer.json")).map_err(|e| anyhow!("{e}"))?,
        })
    }

    /// Sin decirle de qué idioma, lo detecta. Conserva los renglones y las viñetas. Devuelve
    /// también de cuál a cuál tradujo.
    pub fn traducir(
        &mut self,
        t: &str,
        de: Option<&str>,
        a: Option<&str>,
        avance: &mut dyn FnMut(f32),
    ) -> Result<(String, &'static str, &'static str)> {
        let de = match de {
            Some(d) => idiomas::VERSOR.iter().find(|i| i.codigo == d).context("Ese idioma no se sabe traducir")?.codigo,
            None => texto::idioma(t),
        };
        let a = idiomas::destino(de, a);
        let total = t.len().max(1) as f32;
        let (mut salida, mut hecho) = (String::new(), 0);
        for (i, renglon) in t.lines().enumerate() {
            if i > 0 {
                salida.push('\n');
            }
            let inicio = renglon.find(char::is_alphanumeric).unwrap_or(renglon.len());
            // Los signos de apertura son de la frase, no de la viñeta.
            let inicio = renglon[..inicio].trim_end_matches(['¿', '¡', '"', '«', '(', '“', '\'']).len();
            let (vineta, frases) = renglon.split_at(inicio);
            salida.push_str(vineta);
            for (j, f) in texto::frases(frases, MAX_LETRAS).into_iter().enumerate() {
                if j > 0 {
                    salida.push(' ');
                }
                if f.chars().any(char::is_alphabetic) {
                    let (dado, fin) = con_punto(f);
                    let hecho = self.frase(&dado, de, a)?;
                    salida.push_str(&devolver_final(&hecho, f, fin, a));
                } else {
                    salida.push_str(f);
                }
                hecho += f.len();
                avance((hecho as f32 / total).min(1.0));
            }
        }
        ensure!(!salida.trim().is_empty(), "No hay nada que traducir");
        Ok((salida, de, a))
    }

    fn frase(&mut self, t: &str, de: &str, a: &str) -> Result<String> {
        let idioma = |s| IDIOMAS.iter().position(|x| *x == s).unwrap_or(2) as i64;
        let fichas = self.palabras.encode(t, false).map_err(|e| anyhow!("{e}"))?;
        let ids: Vec<i64> = fichas.get_ids().iter().map(|&i| i64::from(i)).collect();
        let n = ids.len();
        let mut o = self.lee.run(vec![
            ("input_ids", SessionInputValue::from(Tensor::from_array(([1, n], ids))?)),
            ("languages", SessionInputValue::from(Tensor::from_array(([2usize], vec![idioma(de), idioma(a)]))?)),
        ])?;
        let memoria: DynValue = o.remove("memory").ok_or_else(|| anyhow!("el modelo no respondió"))?;
        drop(o);
        let mut pasado: DynValue = Tensor::from_array(([6usize, 1, 8, 0, 64], Vec::<f16>::new()))?.into_dyn();
        let mut dicho: Vec<u32> = vec![1];
        let tope = MAX_FICHAS.min(n * 3 + 24);
        while dicho.len() < tope {
            let ultima = i64::from(dicho[dicho.len() - 1]);
            let mut o = self.escribe.run(vec![
                ("token", SessionInputValue::from(Tensor::from_array(([1usize, 1], vec![ultima]))?)),
                ("memory", SessionInputValue::from(&memoria)),
                ("past", SessionInputValue::from(pasado)),
            ])?;
            pasado = o.remove("present").ok_or_else(|| anyhow!("el modelo no respondió"))?;
            let mut l: Vec<f32> = o["logits"].try_extract_tensor::<f16>()?.1.iter().map(|x| x.to_f32()).collect();
            l[0] = f32::NEG_INFINITY;
            // No repetir tres fichas seguidas ya dichas: evita que se quede en bucle.
            if dicho.len() >= 3 {
                let fin = &dicho[dicho.len() - 2..];
                for w in dicho.windows(3).filter(|w| &w[..2] == fin) {
                    l[w[2] as usize] = f32::NEG_INFINITY;
                }
            }
            let mejor = l.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(2, |m| m.0) as u32;
            if mejor == 2 {
                break;
            }
            dicho.push(mejor);
        }
        Ok(self.palabras.decode(&dicho, true).map_err(|e| anyhow!("{e}"))?.trim().to_owned())
    }
}

/// El modelo falla si la frase no acaba en punto, y con las exclamaciones. Se le da siempre
/// un punto y luego se devuelve el final de verdad.
fn con_punto(t: &str) -> (String, &str) {
    let base = t.trim_start_matches('¡').trim_end_matches(['!', ':', ';', ',']);
    let fin = &t[t.len() - (t.trim_start_matches('¡').len() - base.len())..];
    if fin.is_empty() && base.ends_with(['.', '?', '…']) {
        return (base.to_owned(), "");
    }
    (format!("{base}."), if fin.is_empty() { "." } else { fin })
}

/// Pone el final de verdad en lugar del punto añadido.
fn devolver_final(hecho: &str, original: &str, fin: &str, a: &str) -> String {
    let mut s = if fin.is_empty() { hecho.to_owned() } else { hecho.trim_end_matches('.').to_owned() };
    if fin.starts_with('!') {
        s.push_str(fin);
        if a == "es" {
            s.insert(0, '¡');
        }
    } else if fin != "." {
        s.push_str(fin);
    }
    // La primera letra, como estaba.
    let primera = |t: &str| t.char_indices().find(|c| c.1.is_alphabetic());
    if let (Some((_, o)), Some((i, c))) = (primera(original), primera(&s))
        && o.is_uppercase()
        && c.is_lowercase()
    {
        s.replace_range(i..i + c.len_utf8(), &c.to_uppercase().to_string());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calco_ofrece_los_idiomas_del_modelo() {
        let mut v: Vec<_> = idiomas::VERSOR.iter().map(|i| i.codigo).collect();
        v.sort_unstable();
        assert_eq!(v, IDIOMAS);
    }

    #[test]
    fn el_final_de_la_frase_se_conserva() {
        for (t, dado, hecho, a, queda) in [
            ("Save changes", "Save changes.", "guarda cambios.", "es", "Guarda cambios"),
            ("See you!", "See you.", "Te vemos.", "es", "¡Te vemos!"),
            ("¡Hasta luego!", "Hasta luego.", "See you later.", "en", "See you later!"),
            ("Shopping list:", "Shopping list.", "Lista de compras.", "es", "Lista de compras:"),
            ("Ready?", "Ready?", "¿Listo?", "es", "¿Listo?"),
            ("One. Two.", "One. Two.", "Uno. Dos.", "es", "Uno. Dos."),
            ("git", "git.", "git.", "es", "git"),
        ] {
            let (d, fin) = con_punto(t);
            assert_eq!(d, dado);
            assert_eq!(devolver_final(hecho, t, fin, a), queda);
        }
    }
}
