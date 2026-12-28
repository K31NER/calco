//! Lee en voz alta, con las voces de Windows o con Supertonic 3.

use std::{path::Path, sync::mpsc};

use anyhow::{Context, Result, anyhow, ensure};
use ort::{
    session::{Session, SessionInputValue},
    value::Tensor,
};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;
use windows::{
    Media::SpeechSynthesis::SpeechSynthesizer,
    Storage::Streams::DataReader,
    Win32::{
        Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC},
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::{HSTRING, PCWSTR},
};

use crate::{sesion, texto};

/// Prepara un trozo mientras suena el anterior, para que no haya pausas.
fn sonar(trozos: Vec<String>, mut decir: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<()> {
    ensure!(!trozos.is_empty(), "No hay nada que leer");
    let (manda, recibe) = mpsc::sync_channel::<Vec<u8>>(1);
    std::thread::scope(|s| {
        let altavoz = s.spawn(move || -> Result<()> {
            for w in recibe {
                let ok = unsafe { PlaySoundW(PCWSTR(w.as_ptr().cast()), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
                ensure!(ok.as_bool(), "no se pudo reproducir el sonido");
            }
            Ok(())
        });
        for t in trozos {
            // Si el altavoz falló, su error es el que cuenta.
            if manda.send(decir(&t)?).is_err() {
                break;
            }
        }
        drop(manda);
        altavoz.join().map_err(|_| anyhow!("no se pudo reproducir el sonido"))?
    })
}

fn trozos(t: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for renglon in t.lines() {
        let mut nuevo = true;
        for f in texto::frases(renglon, 280).into_iter().filter(|f| f.chars().any(char::is_alphanumeric)) {
            match v.last_mut() {
                // Las frases cortas del mismo renglón van juntas: suena más natural.
                Some(u) if !nuevo && u.chars().count() + f.chars().count() < 200 => {
                    u.push(' ');
                    u.push_str(f);
                }
                _ => v.push(f.to_owned()),
            }
            nuevo = false;
        }
    }
    v
}

pub fn windows(t: &str) -> Result<()> {
    let voz = Windows::para(texto::idioma(t))?;
    sonar(trozos(t), |t| voz.decir(t))
}

struct Windows(SpeechSynthesizer);

impl Windows {
    /// La voz de ese idioma o, si no hay, la que tenga Windows por defecto.
    fn para(idioma: &str) -> Result<Windows> {
        unsafe {
            // Si ya estaba iniciado, no importa.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let s = SpeechSynthesizer::new().context("Windows no tiene voces instaladas")?;
        for v in SpeechSynthesizer::AllVoices()? {
            if v.Language()?.to_string().to_lowercase().starts_with(idioma) {
                s.SetVoice(&v)?;
                break;
            }
        }
        Ok(Windows(s))
    }

    fn decir(&self, t: &str) -> Result<Vec<u8>> {
        let flujo = self.0.SynthesizeTextToStreamAsync(&HSTRING::from(t))?.join()?;
        let n = flujo.Size()? as u32;
        let lector = DataReader::CreateDataReader(&flujo.GetInputStreamAt(0)?)?;
        lector.LoadAsync(n)?.join()?;
        let mut b = vec![0; n as usize];
        lector.ReadBytes(&mut b)?;
        Ok(b)
    }
}

/// Un WAV mono de 16 bits.
pub fn wav(x: &[f32], hz: u32) -> Vec<u8> {
    let datos = (x.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + x.len() * 2);
    b.extend(b"RIFF");
    b.extend((36 + datos).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 1, 0]);
    b.extend(hz.to_le_bytes());
    b.extend((hz * 2).to_le_bytes());
    b.extend([2, 0, 16, 0]);
    b.extend(b"data");
    b.extend(datos.to_le_bytes());
    b.extend(x.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
    b
}

/// Supertonic 3, según el ejemplo oficial en Rust (Supertone, MIT).
pub struct Supertonic {
    dura: Session,
    lee: Session,
    dibuja: Session,
    suena: Session,
    letras: Vec<i64>,
    /// La voz: cómo suena y cuánto dura cada cosa.
    estilo: [(Vec<usize>, Vec<f32>); 2],
    hz: u32,
    /// Muestras que abarca cada paso, y bandas.
    paso: usize,
    bandas: usize,
}

/// Más pasos suenan mejor y tardan más; con 8 es lo que usa TTS-Local.
const PASOS: usize = 8;
const VELOCIDAD: f32 = 1.05;

impl Supertonic {
    pub fn abrir(dir: &Path) -> Result<Supertonic> {
        let json = |n: &str| -> Result<Value> { Ok(serde_json::from_slice(&std::fs::read(dir.join(n))?)?) };
        let c = json("tts.json")?;
        let numero = |a: &str, b: &str| c[a][b].as_u64().map(|n| n as usize).ok_or_else(|| anyhow!("falta {a}.{b}"));
        let junta = numero("ttl", "chunk_compress_factor")?;
        let voz = json("F1.json")?;
        let parte = |n: &str| -> Result<(Vec<usize>, Vec<f32>)> {
            fn aplanar(v: &Value, a: &mut Vec<f32>) {
                match v {
                    Value::Array(l) => l.iter().for_each(|x| aplanar(x, a)),
                    v => a.push(v.as_f64().unwrap_or_default() as f32),
                }
            }
            let mut datos = Vec::new();
            aplanar(&voz[n]["data"], &mut datos);
            Ok((serde_json::from_value(voz[n]["dims"].clone())?, datos))
        };
        Ok(Supertonic {
            dura: sesion(&dir.join("duration_predictor.onnx"))?,
            lee: sesion(&dir.join("text_encoder.onnx"))?,
            dibuja: sesion(&dir.join("vector_estimator.onnx"))?,
            suena: sesion(&dir.join("vocoder.onnx"))?,
            letras: serde_json::from_value(json("unicode_indexer.json")?)?,
            estilo: [parte("style_ttl")?, parte("style_dp")?],
            hz: numero("ae", "sample_rate")? as u32,
            paso: numero("ae", "base_chunk_size")? * junta,
            bandas: numero("ttl", "latent_dim")? * junta,
        })
    }

    pub fn leer(&mut self, t: &str) -> Result<()> {
        let idioma = texto::idioma(t);
        sonar(trozos(t), |t| Ok(wav(&self.decir(t, idioma)?, self.hz)))
    }

    /// Un trozo de hasta 300 letras, como sonido.
    pub fn decir(&mut self, t: &str, idioma: &str) -> Result<Vec<f32>> {
        let ids: Vec<i64> =
            preparar(t, idioma).chars().map(|c| self.letras.get(c as usize).copied().unwrap_or(-1)).collect();
        let n = ids.len();
        let ids = Tensor::from_array(([1, n], ids))?;
        let hay = Tensor::from_array(([1, 1, n], vec![1.0f32; n]))?;
        let [suena, dura] = &self.estilo;
        let suena = Tensor::from_array((suena.0.clone(), suena.1.clone()))?;
        let dura = Tensor::from_array((dura.0.clone(), dura.1.clone()))?;
        let segundos = {
            let o = self.dura.run(ort::inputs! { "text_ids" => &ids, "style_dp" => &dura, "text_mask" => &hay })?;
            o["duration"].try_extract_tensor::<f32>()?.1[0] / VELOCIDAD
        };
        ensure!(segundos.is_finite() && (0.0..120.0).contains(&segundos), "Supertonic no pudo leer ese texto");
        let muestras = (segundos * self.hz as f32) as usize;
        let largo = muestras.div_ceil(self.paso).max(1);
        let mut o = self.lee.run(ort::inputs! { "text_ids" => &ids, "style_ttl" => &suena, "text_mask" => &hay })?;
        let leido = o.remove("text_emb").ok_or_else(|| anyhow!("el modelo no respondió"))?;
        drop(o);
        let todo = Tensor::from_array(([1, 1, largo], vec![1.0f32; largo]))?;
        let total = Tensor::from_array(([1], vec![PASOS as f32]))?;
        let mut azar = Azar(0x9E37_79B9_7F4A_7C15);
        let ruido = (0..self.bandas * largo).map(|_| azar.normal()).collect::<Vec<f32>>();
        let mut x = Tensor::from_array(([1, self.bandas, largo], ruido))?.into_dyn();
        for i in 0..PASOS {
            let mut o = self.dibuja.run(ort::inputs! {
                "noisy_latent" => SessionInputValue::from(x),
                "text_emb" => &leido,
                "style_ttl" => &suena,
                "latent_mask" => &todo,
                "text_mask" => &hay,
                "current_step" => Tensor::from_array(([1], vec![i as f32]))?,
                "total_step" => &total
            })?;
            x = o.remove("denoised_latent").ok_or_else(|| anyhow!("el modelo no respondió"))?;
        }
        let o = self.suena.run(ort::inputs! { "latent" => x })?;
        let s = o["wav_tts"].try_extract_tensor::<f32>()?.1;
        Ok(s[..muestras.min(s.len())].to_vec())
    }
}

/// Deja el texto como lo espera Supertonic.
fn preparar(t: &str, idioma: &str) -> String {
    let mut s = String::new();
    for c in t.nfkd() {
        let c = match c {
            '–' | '‑' | '—' => '-',
            '“' | '”' => '"',
            '‘' | '’' | '´' | '`' => '\'',
            '_' | '[' | ']' | '|' | '/' | '#' | '→' | '←' => ' ',
            '\\' | '♥' | '☆' | '♡' | '©' => continue,
            '\u{2600}'..='\u{27BF}' | '\u{1F000}'..='\u{1FAFF}' => continue,
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if matches!(c, ',' | '.' | '!' | '?' | ';' | ':') && s.ends_with(' ') {
            s.pop();
        }
        if !(c == ' ' && s.ends_with(' ')) {
            s.push(c);
        }
    }
    let mut s = s.trim().replace('@', if idioma == "es" { " arroba " } else { " at " });
    if !s.ends_with(['.', '!', '?', ';', ':', ',', '\'', '"', ')', '}', '…', '»']) {
        s.push('.');
    }
    format!("<{idioma}>{s}</{idioma}>")
}

struct Azar(u64);

impl Azar {
    fn uno(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 + 0.5) / (1u32 << 24) as f32
    }

    fn normal(&mut self) -> f32 {
        (-2.0 * self.uno().ln()).sqrt() * (std::f32::consts::TAU * self.uno()).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepara_el_texto_para_supertonic() {
        assert_eq!(preparar("Hola , «mundo»  — a_b 😀", "es"), "<es>Hola, «mundo» - a b.</es>");
        assert_eq!(preparar("a@b.c?", "en"), "<en>a at b.c?</en>");
    }

    #[test]
    fn lee_por_trozos_cortos() {
        assert_eq!(trozos("Hola. Adiós.\n\n---\nOtro renglón"), ["Hola. Adiós.", "Otro renglón"]);
        let largo = "Una frase cualquiera de unas cuantas palabras. ".repeat(20);
        let v = trozos(&largo);
        assert!(v.len() > 3 && v.iter().all(|t| t.chars().count() <= 280));
        assert!(trozos(" \n--").is_empty());
    }

    #[test]
    fn el_azar_es_normal() {
        let mut a = Azar(7);
        let v: Vec<f32> = (0..20_000).map(|_| a.normal()).collect();
        let media = v.iter().sum::<f32>() / v.len() as f32;
        let var = v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32;
        assert!(media.abs() < 0.03 && (var - 1.0).abs() < 0.05, "{media} {var}");
    }

    /// Lo que dicen las voces, oído por Whistle. Necesita `CALCO_MODELOS`.
    #[test]
    #[ignore = "necesita los modelos"]
    fn las_voces_se_entienden() {
        use calco_nucleo::ia::Paquete::{Motor, Whistle};
        let m = std::path::PathBuf::from(std::env::var_os("CALCO_MODELOS").expect("falta CALCO_MODELOS"));
        let oido = crate::transcribir::Whistle::abrir(&Whistle.carpeta(&m)).unwrap();
        let d = tempfile::TempDir::new().unwrap();
        let frase = "La reunión con el equipo es el jueves por la mañana.";
        let oir = |b: Vec<u8>| {
            let r = d.path().join("v.wav");
            std::fs::write(&r, b).unwrap();
            let t = oido.transcribir(&crate::audio::leer(&r).unwrap(), None, &mut |_| {}).unwrap();
            println!("{t}");
            t.to_lowercase()
        };
        assert!(oir(Windows::para("es").unwrap().decir(frase).unwrap()).contains("jueves"));

        ocria::init_runtime(Some(&Motor.carpeta(&m).join("onnxruntime.dll")), 0).unwrap();
        let t = std::time::Instant::now();
        let mut s = super::Supertonic::abrir(&calco_nucleo::ia::Paquete::Supertonic.carpeta(&m)).unwrap();
        println!("carga {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let x = s.decir(frase, "es").unwrap();
        println!("{:.1} s de voz en {:?}", x.len() as f32 / s.hz as f32, t.elapsed());
        assert!(oir(wav(&x, s.hz)).contains("jueves"));
        // Un sonido vacío también acaba.
        sonar(vec!["x".into()], |_| Ok(wav(&[0.0; 800], 16_000))).unwrap();
    }
}
