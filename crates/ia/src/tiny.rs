//! Voz a texto con TinyASR.

use std::path::Path;

use anyhow::{Result, anyhow, ensure};
use calco_nucleo::{
    captura::{Frase, Quien},
    ia::Paquete,
    idiomas::paquete_de,
};
use tinyasr::{DEFAULT_BEAM, Models, Transcription, Word};

use crate::{audio::HZ, directo::Oyente};

pub struct Tiny {
    paquete: Paquete,
    modelos: Models,
}

impl Tiny {
    /// `modelos` es la carpeta de todos los modelos.
    pub fn abrir(modelos: &Path, idioma: &str) -> Result<Tiny> {
        let paquete = paquete_de(idioma).ok_or_else(|| anyhow!("TinyASR no conoce ese idioma: {idioma}"))?;
        let dir = paquete.carpeta(modelos);
        let voz = paquete.archivos().next().ok_or_else(|| anyhow!("falta el modelo de {idioma}"))?;
        let mal = |e| anyhow!("TinyASR no arrancó: {e}");
        let mut m = Models::load_file(dir.join(voz.nombre), dir.join("silero_vad.onnx")).map_err(mal)?;
        m.set_para_file(Some(&dir.join("tinypar.tpar"))).map_err(mal)?;
        // Con más hilos apenas gana y molesta al resto del equipo.
        m.set_threads(std::thread::available_parallelism().map_or(1, |n| n.get().min(4)));
        Ok(Tiny { paquete, modelos: m })
    }

    /// Lo que hay cargado vale para este idioma.
    pub fn sirve(&self, idioma: &str) -> bool {
        paquete_de(idioma) == Some(self.paquete)
    }

    pub fn transcribir(&self, x: &[f32], idioma: &str, avance: &mut dyn FnMut(f32)) -> Result<String> {
        let mut t = Transcription::new(&self.modelos, idioma, DEFAULT_BEAM).map_err(|e| anyhow!("{e}"))?;
        t.push(x);
        t.finish();
        let mut palabras = Vec::new();
        while let Some(trozo) = t.next() {
            palabras.extend(trozo);
            avance((t.position() / t.duration().max(0.1)).min(1.0));
        }
        let texto = juntar(&palabras);
        ensure!(!texto.is_empty(), "No se oye ninguna voz en el audio");
        Ok(texto)
    }
}

/// Entiende el sonido según llega, frase a frase.
pub struct EnDirecto<'m> {
    modelos: &'m Models,
    idioma: String,
    quien: Quien,
    /// Lo que se está oyendo. Tras una pausa empieza otro.
    t: Option<Transcription<'m>>,
    /// Muestras oídas antes de `t`, y en total.
    antes: u64,
    oidas: u64,
}

impl Tiny {
    /// Separar en párrafos obliga a esperar varias frases: en directo se quita.
    pub fn sin_parrafos(mut self) -> Result<Tiny> {
        self.modelos.set_para(None).map_err(|e| anyhow!("{e}"))?;
        Ok(self)
    }

    pub fn en_directo(&self, idioma: &str, quien: Quien) -> EnDirecto<'_> {
        EnDirecto { modelos: &self.modelos, idioma: idioma.into(), quien, t: None, antes: 0, oidas: 0 }
    }
}

impl EnDirecto<'_> {
    fn dichas(&mut self) -> Vec<Frase> {
        let (antes, quien) = (self.antes * 1000 / HZ as u64, self.quien);
        let frase = |p: Vec<Word>| Frase {
            quien,
            inicio_ms: antes + p.first().map_or(0, |w| (w.start.max(0.0) * 1000.0) as u64),
            texto: juntar(&p),
        };
        self.t.iter_mut().flatten().map(frase).collect()
    }
}

impl Oyente for EnDirecto<'_> {
    fn oir(&mut self, x: &[f32]) -> Result<Vec<Frase>> {
        if self.t.is_none() {
            let t = Transcription::new(self.modelos, &self.idioma, DEFAULT_BEAM).map_err(|e| anyhow!("{e}"))?;
            (self.t, self.antes) = (Some(t), self.oidas);
        }
        self.oidas += x.len() as u64;
        if let Some(t) = &mut self.t {
            t.push(x);
        }
        Ok(self.dichas())
    }

    fn acabar(&mut self) -> Result<Vec<Frase>> {
        if let Some(t) = &mut self.t {
            t.finish();
        }
        let v = self.dichas();
        self.t = None;
        Ok(v)
    }
}

pub fn juntar(palabras: &[Word]) -> String {
    let mut s = String::new();
    for p in palabras {
        let salto = p.text.starts_with('\n');
        if !(p.join || salto || s.is_empty() || s.ends_with('\n')) {
            s.push(' ');
        }
        s.push_str(&p.text);
    }
    s.trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn juntar_respeta_las_palabras_pegadas() {
        let w = |text: &str, join| Word { text: text.into(), start: 0.0, end: 0.0, join };
        assert_eq!(juntar(&[w("Hola,", false), w("mundo.", false)]), "Hola, mundo.");
        assert_eq!(juntar(&[w("今", false), w("日", true), w("は", true)]), "今日は");
        // TinyASR manda el salto de párrafo como si fuera otra palabra.
        assert_eq!(juntar(&[w("Uno.", false), w("\n\n", false), w("Dos.", false)]), "Uno.\n\nDos.");
        assert_eq!(juntar(&[]), "");
    }
}
