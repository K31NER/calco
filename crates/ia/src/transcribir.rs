//! Voz a texto con Whistle o con Cohere Transcribe 2.0 Nano.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_ulonglong},
    path::Path,
    ptr,
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use half::f16;
use ort::{
    session::{Session, SessionInputValue},
    value::{DynValue, Tensor},
};
use tokenizers::Tokenizer;

use crate::{
    audio::{HZ, tramos},
    sesion,
};

type Cargar = unsafe extern "C" fn(*const u8, c_ulonglong) -> c_int;
type Fallo = unsafe extern "C" fn() -> *const c_char;
type Transcribir =
    unsafe extern "C" fn(*const f32, c_int, *const c_char, *const c_char, c_int, *mut c_char, c_int) -> c_int;

pub struct Whistle {
    transcribir: Transcribir,
    fallo: Fallo,
}

impl Whistle {
    pub fn abrir(dir: &Path) -> Result<Whistle> {
        let modelo = std::fs::read(dir.join("whistle.cact")).context("no se pudo leer Whistle")?;
        unsafe {
            // El motor se queda cargado hasta que se cierre el proceso.
            let lib = Box::leak(Box::new(libloading::Library::new(dir.join("libneedle.dll"))?));
            let cargar = lib.get::<Cargar>(b"needle_load")?;
            let w = Whistle { transcribir: *lib.get(b"needle_transcribe")?, fallo: *lib.get(b"needle_last_error")? };
            // Puede seguir leyendo del modelo mientras transcribe.
            let modelo = modelo.leak();
            if cargar(modelo.as_ptr(), modelo.len() as u64) < 0 {
                bail!("Whistle no arrancó: {}", w.motivo());
            }
            Ok(w)
        }
    }

    fn motivo(&self) -> String {
        let p = unsafe { (self.fallo)() };
        if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
    }

    /// El texto y el idioma de un tramo de hasta 30 segundos. Sin idioma, lo adivina.
    fn tramo(&self, x: &[f32], idioma: Option<&CStr>) -> Result<(String, String)> {
        // Con menos de medio segundo no hay nada que entender.
        if x.len() < HZ / 2 {
            return Ok(Default::default());
        }
        let mut sale = vec![0u8; 1 << 16];
        let habla = idioma.map_or(ptr::null(), CStr::as_ptr);
        let n = unsafe {
            let (p, cabe) = (sale.as_mut_ptr().cast(), sale.len() as c_int);
            (self.transcribir)(x.as_ptr(), x.len() as c_int, habla, ptr::null(), 0, p, cabe)
        };
        ensure!(n >= 0, "Whistle falló: {}", self.motivo());
        let json = CStr::from_bytes_until_nul(&sale).context("Whistle respondió algo que no se entiende")?;
        let v: serde_json::Value = serde_json::from_slice(json.to_bytes())?;
        let de = |c: &str| v[c].as_str().unwrap_or_default().trim().to_owned();
        Ok((de("text"), de("language")))
    }

    pub fn transcribir(&self, x: &[f32], idioma: Option<&str>, avance: &mut dyn FnMut(f32)) -> Result<String> {
        let idioma = idioma.map(CString::new).transpose()?;
        juntar(&tramos(x, 30), avance, |t| Ok(self.tramo(t, idioma.as_deref())?.0))
    }

    /// Un trozo suelto, de hasta 30 segundos; vacío si no se oye ninguna voz.
    pub fn trozo(&self, x: &[f32], idioma: Option<&str>) -> Result<String> {
        let idioma = idioma.map(CString::new).transpose()?;
        Ok(self.tramo(x, idioma.as_deref())?.0)
    }

    /// El idioma en el que se habla.
    pub fn idioma(&self, x: &[f32]) -> Result<String> {
        for t in tramos(x, 30).into_iter().take(4) {
            let (_, idioma) = self.tramo(t, None)?;
            if !idioma.is_empty() {
                return Ok(idioma);
            }
        }
        bail!("No se oye ninguna voz en el audio")
    }
}

fn juntar(
    tramos: &[&[f32]],
    avance: &mut dyn FnMut(f32),
    mut uno: impl FnMut(&[f32]) -> Result<String>,
) -> Result<String> {
    let mut v = Vec::new();
    for (i, t) in tramos.iter().enumerate() {
        v.push(uno(t)?);
        avance((i + 1) as f32 / tramos.len() as f32);
    }
    v.retain(|t| !t.is_empty());
    ensure!(!v.is_empty(), "No se oye ninguna voz en el audio");
    Ok(v.join(" "))
}

pub struct Cohere {
    oye: Session,
    escribe: Session,
    palabras: Tokenizer,
    mel: Mel,
}

const CAPAS: usize = 4;

impl Cohere {
    pub fn abrir(dir: &Path) -> Result<Cohere> {
        Ok(Cohere {
            oye: sesion(&dir.join("encoder_model_q4f16.onnx"))?,
            escribe: sesion(&dir.join("decoder_model_merged_q4f16.onnx"))?,
            palabras: Tokenizer::from_file(dir.join("tokenizer.json")).map_err(|e| anyhow!("{e}"))?,
            mel: Mel::nuevo(),
        })
    }

    pub fn transcribir(&mut self, x: &[f32], idioma: &str, avance: &mut dyn FnMut(f32)) -> Result<String> {
        juntar(&tramos(x, 35), avance, |t| self.trozo(t, idioma))
    }

    /// Un trozo suelto, de hasta 35 segundos; vacío si no se oye ninguna voz.
    pub fn trozo(&mut self, x: &[f32], idioma: &str) -> Result<String> {
        if x.len() < HZ / 2 {
            return Ok(String::new());
        }
        let habla = format!("<|{idioma}|>");
        let inicio = [
            "▁",
            "<|startofcontext|>",
            "<|startoftranscript|>",
            "<|emo:undefined|>",
            &habla,
            &habla,
            "<|pnc|>",
            "<|noitn|>",
            "<|notimestamp|>",
            "<|nodiarize|>",
        ];
        let ficha =
            |t: &str| self.palabras.token_to_id(t).map(i64::from).ok_or_else(|| anyhow!("Cohere no conoce {t}"));
        let inicio = inicio.into_iter().map(ficha).collect::<Result<Vec<_>>>()?;
        self.tramo(x, &inicio)
    }

    fn tramo(&mut self, x: &[f32], inicio: &[i64]) -> Result<String> {
        let mel = self.mel.calcular(x);
        let forma = [1, mel.len() / Mel::BANDAS, Mel::BANDAS];
        let mut o =
            self.oye.run(vec![("input_features", SessionInputValue::from(Tensor::from_array((forma, mel))?))])?;
        let oido: DynValue = o.remove("last_hidden_state").ok_or_else(|| anyhow!("el modelo no respondió"))?;
        drop(o);
        let mut memoria: Vec<(String, DynValue)> = Vec::new();
        for i in 0..CAPAS {
            for (de, cabezas) in [("decoder", 4usize), ("encoder", 8)] {
                for que in ["key", "value"] {
                    let vacia = Tensor::from_array(([1, cabezas, 0, 128], Vec::<f16>::new()))?.into_dyn();
                    memoria.push((format!("{i}.{de}.{que}"), vacia));
                }
            }
        }
        // Se habla a unas cuatro palabras por segundo; de ahí sale un tope holgado.
        let tope = 40 + x.len() / HZ * 14;
        let (mut entra, mut dicho) = (inicio.to_vec(), Vec::<u32>::new());
        while dicho.len() < tope {
            let mut en = vec![
                ("input_ids".to_owned(), SessionInputValue::from(Tensor::from_array(([1, entra.len()], entra))?)),
                ("encoder_hidden_states".to_owned(), SessionInputValue::from(&oido)),
            ];
            en.extend(memoria.iter().map(|(n, v)| (format!("past_key_values.{n}"), SessionInputValue::from(v))));
            let mut o = self.escribe.run(en)?;
            let l = o["logits"].try_extract_tensor::<f16>()?.1;
            let ultimo = &l[l.len() - 16_384..];
            let mejor = ultimo.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(3, |m| m.0) as u32;
            for (n, v) in &mut memoria {
                // Lo oído solo se calcula la primera vez; luego puede venir vacío.
                if let Some(nuevo) = o.remove(format!("present.{n}"))
                    && (!n.contains("encoder") || dicho.is_empty())
                {
                    *v = nuevo;
                }
            }
            if mejor == 3 {
                break;
            }
            dicho.push(mejor);
            entra = vec![i64::from(mejor)];
        }
        Ok(self.palabras.decode(&dicho, true).map_err(|e| anyhow!("{e}"))?.trim().to_owned())
    }
}

/// El espectrograma que espera Cohere: 128 bandas de mel, en logaritmo y normalizadas.
struct Mel {
    ventana: [f64; Mel::N],
    filtros: Vec<[f64; Mel::N / 2 + 1]>,
}

impl Mel {
    const N: usize = 512;
    const ANCHO: usize = 400;
    const PASO: usize = 160;
    const BANDAS: usize = 128;

    fn nuevo() -> Mel {
        use std::f64::consts::TAU;
        let mut ventana = [0.0; Mel::N];
        for i in 0..Mel::ANCHO {
            ventana[(Mel::N - Mel::ANCHO) / 2 + i] = 0.5 - 0.5 * (TAU * i as f64 / (Mel::ANCHO - 1) as f64).cos();
        }
        let paso = 6.4f64.ln() / 27.0;
        let a_hz = |m: f64| if m >= 15.0 { 1000.0 * (paso * (m - 15.0)).exp() } else { 200.0 * m / 3.0 };
        let tope = 15.0 + (HZ as f64 / 2.0 / 1000.0).ln() / paso;
        let hz: Vec<f64> = (0..Mel::BANDAS + 2).map(|i| a_hz(tope * i as f64 / (Mel::BANDAS + 1) as f64)).collect();
        let filtros = hz
            .windows(3)
            .map(|h| {
                std::array::from_fn(|j| {
                    let f = j as f64 * HZ as f64 / Mel::N as f64;
                    let sube = (f - h[0]) / (h[1] - h[0]);
                    let baja = (h[2] - f) / (h[2] - h[1]);
                    sube.min(baja).max(0.0) * 2.0 / (h[2] - h[0])
                })
            })
            .collect();
        Mel { ventana, filtros }
    }

    /// Cuadros × bandas, uno detrás de otro.
    fn calcular(&self, x: &[f32]) -> Vec<f32> {
        let y = |i: isize| -> f64 {
            let de = |i: isize| if i < 0 { 0.0 } else { x.get(i as usize).copied().map_or(0.0, f64::from) };
            if (0..x.len() as isize).contains(&i) { de(i) - if i > 0 { 0.97 * de(i - 1) } else { 0.0 } } else { 0.0 }
        };
        let cuadros = x.len() / Mel::PASO + 1;
        let utiles = x.len() / Mel::PASO;
        let mut v = vec![0.0f32; cuadros * Mel::BANDAS];
        for (t, fila) in v.as_chunks_mut::<{ Mel::BANDAS }>().0.iter_mut().enumerate().take(utiles) {
            let desde = (t * Mel::PASO) as isize - (Mel::N / 2) as isize;
            let mut re: [f64; Mel::N] = std::array::from_fn(|i| y(desde + i as isize) * self.ventana[i]);
            let mut im = [0.0; Mel::N];
            fft(&mut re, &mut im);
            for (celda, f) in fila.iter_mut().zip(&self.filtros) {
                let e: f64 = f.iter().enumerate().map(|(j, c)| c * (re[j] * re[j] + im[j] * im[j])).sum();
                *celda = (e + 2f64.powi(-24)).ln() as f32;
            }
        }
        for b in 0..Mel::BANDAS {
            let de = |t: usize| f64::from(v[t * Mel::BANDAS + b]);
            let media = (0..utiles).map(de).sum::<f64>() / utiles.max(1) as f64;
            let varianza = (0..utiles).map(|t| (de(t) - media).powi(2)).sum::<f64>() / (utiles.max(2) - 1) as f64;
            for t in 0..utiles {
                let c = &mut v[t * Mel::BANDAS + b];
                *c = ((f64::from(*c) - media) / (varianza.sqrt() + 1e-5)) as f32;
            }
        }
        v
    }
}

/// Transformada de Fourier en el sitio; el largo es potencia de dos.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut largo = 2;
    while largo <= n {
        let (mitad, giro) = (largo / 2, -std::f64::consts::TAU / largo as f64);
        for k in 0..mitad {
            let (s, c) = (giro * k as f64).sin_cos();
            for i in (k..n).step_by(largo) {
                let j = i + mitad;
                let (a, b) = (re[j] * c - im[j] * s, re[j] * s + im[j] * c);
                (re[j], im[j]) = (re[i] - a, im[i] - b);
                re[i] += a;
                im[i] += b;
            }
        }
        largo *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_transformada_encuentra_el_tono() {
        let mut re: Vec<f64> = (0..512).map(|i| (std::f64::consts::TAU * 37.0 * i as f64 / 512.0).cos()).collect();
        let mut im = vec![0.0; 512];
        fft(&mut re, &mut im);
        for i in 0..512 {
            let esperado = if i == 37 || i == 475 { 256.0 } else { 0.0 };
            assert!((re[i].hypot(im[i]) - esperado).abs() < 1e-9, "{i}");
        }
    }

    #[test]
    fn el_espectrograma_sale_normalizado() {
        let x: Vec<f32> = (0..HZ).map(|i| (i as f32 * 0.2).sin() * (i as f32 / 3000.0).sin()).collect();
        let v = Mel::nuevo().calcular(&x);
        assert_eq!(v.len(), 101 * Mel::BANDAS);
        for b in [0, 60, 127] {
            let c: Vec<f32> = (0..100).map(|t| v[t * Mel::BANDAS + b]).collect();
            let media = c.iter().sum::<f32>() / 100.0;
            let var = c.iter().map(|x| (x - media).powi(2)).sum::<f32>() / 99.0;
            assert!(media.abs() < 1e-3 && (var - 1.0).abs() < 1e-2, "{b}: {media} {var}");
        }
        assert!(v[100 * Mel::BANDAS..].iter().all(|x| *x == 0.0), "el último cuadro es relleno");
    }
}
