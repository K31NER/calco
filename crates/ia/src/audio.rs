//! Lee cualquier audio que entienda Windows y lo deja como lo piden los modelos: mono, 16 kHz.

use std::{
    fs::File,
    io::{BufReader, Read, Seek},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use lewton::inside_ogg::OggStreamReader;
use ogg::PacketReader;
use opus_decoder::OpusDecoder;
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::HSTRING,
};

pub const HZ: usize = 16_000;
/// Con más de esto la memoria se dispararía.
const MAX_HORAS: usize = 4;

pub fn leer(ruta: &Path) -> Result<Vec<f32>> {
    ensure!(ruta.is_file(), "El archivo ya no está en {}", ruta.display());
    let leido = if es_ogg(ruta)? { descifrar_ogg(ruta, HZ) } else { descifrar(ruta) };
    let (muestras, hz) = leido.context("No se pudo leer este audio")?;
    ensure!(!muestras.is_empty(), "El archivo no tiene sonido");
    Ok(a_16k(&muestras, hz))
}

pub fn es_ogg(ruta: &Path) -> Result<bool> {
    let mut inicio = [0; 4];
    Ok(File::open(ruta)?.read_exact(&mut inicio).is_ok() && &inicio == b"OggS")
}

const PISTA: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

/// Las muestras en mono y su frecuencia.
fn descifrar(ruta: &Path) -> Result<(Vec<f32>, usize)> {
    unsafe {
        // Si ya estaba iniciado, no importa.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let lector = MFCreateSourceReaderFromURL(&HSTRING::from(ruta), None)?;
        lector.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        lector.SetStreamSelection(PISTA, true)?;
        let pedido = MFCreateMediaType()?;
        pedido.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        pedido.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        lector.SetCurrentMediaType(PISTA, None, &pedido)?;
        let forma = || -> Result<(usize, usize)> {
            let t = lector.GetCurrentMediaType(PISTA)?;
            let hz = t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? as usize;
            Ok((hz, (t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize).max(1)))
        };
        let (mut hz, mut canales) = forma()?;
        let mut v: Vec<f32> = Vec::new();
        loop {
            let (mut marcas, mut muestra) = (0, None);
            lector.ReadSample(PISTA, 0, None, Some(&mut marcas), None, Some(&mut muestra))?;
            if marcas & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                (hz, canales) = forma()?;
            }
            if let Some(m) = muestra {
                let b = m.ConvertToContiguousBuffer()?;
                let (mut p, mut n) = (std::ptr::null_mut(), 0);
                b.Lock(&mut p, None, Some(&mut n))?;
                let bytes = std::slice::from_raw_parts(p, n as usize);
                let x = |c: &[u8; 4]| f32::from_le_bytes(*c);
                v.extend(
                    bytes
                        .chunks_exact(4 * canales)
                        .map(|f| f.as_chunks::<4>().0.iter().map(x).sum::<f32>() / canales as f32),
                );
                b.Unlock()?;
            }
            if marcas & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok((v, hz));
            }
            ensure!(v.len() < MAX_HORAS * 3600 * hz, "El audio dura más de {MAX_HORAS} horas");
        }
    }
}

/// OGG, con OPUS (las notas de voz de WhatsApp) o Vorbis dentro. Windows no suele leerlo.
/// Las muestras en mono y su frecuencia; con OPUS se puede elegir.
pub fn descifrar_ogg(ruta: &Path, hz_opus: usize) -> Result<(Vec<f32>, usize)> {
    let mut paquetes = PacketReader::new(BufReader::new(File::open(ruta)?));
    let cabecera = paquetes.read_packet_expected()?;
    if cabecera.data.starts_with(b"OpusHead") && cabecera.data.len() >= 19 {
        return Ok((opus(paquetes, &cabecera.data, hz_opus)?, hz_opus));
    }
    let mut v = Vec::new();
    let mut de = OggStreamReader::new(BufReader::new(File::open(ruta)?))?;
    let (hz, canales) = (de.ident_hdr.audio_sample_rate as usize, usize::from(de.ident_hdr.audio_channels).max(1));
    while let Some(p) = de.read_dec_packet_itl()? {
        let media = |f: &[i16]| f.iter().map(|s| f32::from(*s) / 32768.0).sum::<f32>() / canales as f32;
        v.extend(p.chunks_exact(canales).map(media));
        ensure!(v.len() < MAX_HORAS * 3600 * hz, "El audio dura más de {MAX_HORAS} horas");
    }
    Ok((v, hz))
}

fn opus<R: Read + Seek>(mut paquetes: PacketReader<R>, cabecera: &[u8], hz: usize) -> Result<Vec<f32>> {
    ensure!(cabecera[18] == 0, "Este audio tiene más de dos canales");
    let mut d = OpusDecoder::new(hz as u32, 1)?;
    let mut trozo = vec![0.0; d.max_frame_size_per_channel()];
    let mut v = Vec::new();
    // Después de la cabecera van los comentarios.
    paquetes.read_packet_expected()?;
    while let Some(p) = paquetes.read_packet()? {
        // Un paquete roto es un hueco de milisegundos, no motivo para perder el resto.
        if let Ok(n) = d.decode_float(&p.data, &mut trozo, false) {
            v.extend_from_slice(&trozo[..n]);
        }
        ensure!(v.len() < MAX_HORAS * 3600 * hz, "El audio dura más de {MAX_HORAS} horas");
    }
    // Lo primero es relleno del codificador, contado a 48 kHz.
    let sobra = usize::from(u16::from_le_bytes([cabecera[10], cabecera[11]])) * hz / 48_000;
    v.drain(..sobra.min(v.len()));
    Ok(v)
}

/// Cambia la frecuencia con un filtro que evita que los agudos se cuelen como ruido.
fn a_16k(x: &[f32], hz: usize) -> Vec<f32> {
    if hz == HZ {
        return x.to_vec();
    }
    let paso = hz as f64 / HZ as f64;
    let corte = (1.0 / paso).min(1.0);
    let alcance = (16.0 / corte).ceil() as isize;
    let n = (x.len() as f64 / paso) as usize;
    // Las posiciones se repiten cada HZ/mcd muestras: basta calcular esos filtros una vez.
    let mcd = (1..=hz.min(HZ)).rev().find(|d| hz.is_multiple_of(*d) && HZ.is_multiple_of(*d)).unwrap_or(1);
    let fases = HZ / mcd;
    let filtro: Vec<Vec<f32>> = (0..fases.min(n.max(1)))
        .map(|f| {
            let resto = (f as f64 * paso).fract();
            let mut v: Vec<f64> = (-alcance..=alcance)
                .map(|k| {
                    let d = k as f64 - resto;
                    let s = d * corte * std::f64::consts::PI;
                    let sinc = if s.abs() < 1e-9 { 1.0 } else { s.sin() / s };
                    let v = d / (alcance as f64 + 1.0);
                    sinc * (0.5 + 0.5 * (v * std::f64::consts::PI).cos())
                })
                .collect();
            let suma: f64 = v.iter().sum();
            v.iter_mut().for_each(|c| *c /= suma);
            v.into_iter().map(|c| c as f32).collect()
        })
        .collect();
    (0..n)
        .map(|i| {
            let centro = (i as f64 * paso) as isize;
            let de = |k: usize| x.get((centro + k as isize - alcance) as usize).copied().unwrap_or(0.0);
            filtro[i % fases].iter().enumerate().map(|(k, c)| c * de(k)).sum()
        })
        .collect()
}

/// Parte el audio en tramos de hasta `max` segundos, cortando donde hay más silencio.
pub fn tramos(x: &[f32], max: usize) -> Vec<&[f32]> {
    const VENTANA: usize = HZ / 10;
    let (tope, margen) = (max * HZ, 5 * HZ);
    let (mut v, mut resto) = (Vec::new(), x);
    while resto.len() > tope {
        let desde = tope - margen;
        let fuerza = |i: &usize| resto[desde + i * VENTANA..][..VENTANA].iter().map(|s| s * s).sum::<f32>();
        let i = (0..margen / VENTANA).min_by(|a, b| fuerza(a).total_cmp(&fuerza(b))).unwrap_or(0);
        let (a, b) = resto.split_at(desde + i * VENTANA + VENTANA / 2);
        v.push(a);
        resto = b;
    }
    v.push(resto);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tono(hz: usize, f: f64, s: f64) -> Vec<f32> {
        (0..(hz as f64 * s) as usize).map(|i| (i as f64 / hz as f64 * f * std::f64::consts::TAU).sin() as f32).collect()
    }
    fn fuerza(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn cambia_la_frecuencia_sin_estropear_la_voz() {
        for hz in [8_000, 22_050, 44_100, 48_000] {
            let y = a_16k(&tono(hz, 440.0, 0.5), hz);
            assert_eq!(y.len(), 8_000, "{hz}");
            let bueno = tono(HZ, 440.0, 0.5);
            let peor = y.iter().zip(&bueno).skip(200).take(7_600).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(peor < 0.01, "{hz}: {peor}");
        }
        // Lo que no cabe en 16 kHz desaparece en vez de sonar a otra cosa.
        assert!(fuerza(&a_16k(&tono(48_000, 12_000.0, 0.5), 48_000)[200..7_800]) < 0.01);
    }

    #[test]
    fn corta_en_el_silencio() {
        let mut x = vec![0.5; 40 * HZ];
        x[27 * HZ..27 * HZ + HZ / 2].fill(0.0);
        let t = tramos(&x, 30);
        assert_eq!(t.iter().map(|t| t.len()).sum::<usize>(), x.len());
        assert_eq!(t.len(), 2);
        assert!((27 * HZ..=27 * HZ + HZ / 2).contains(&t[0].len()), "{}", t[0].len());
        assert_eq!(tramos(&x[..HZ], 30).len(), 1);
    }

    #[test]
    fn lee_un_wav_y_explica_lo_que_no_puede() {
        let d = tempfile::TempDir::new().unwrap();
        let r = d.path().join("tono ñ.wav");
        std::fs::write(&r, crate::voz::wav(&tono(44_100, 440.0, 0.25), 44_100)).unwrap();
        let y = leer(&r).unwrap();
        assert!((3_900..=4_000).contains(&y.len()), "{}", y.len());
        assert!((fuerza(&y[200..3_800]) - 0.707).abs() < 0.02);

        let malo = d.path().join("no.mp3");
        std::fs::write(&malo, "no soy un audio").unwrap();
        assert!(format!("{:#}", leer(&malo).unwrap_err()).contains("No se pudo leer"));
        assert!(format!("{:#}", leer(&d.path().join("x.wav")).unwrap_err()).contains("ya no está"));
    }

    /// Las notas de voz de WhatsApp son OPUS, que Windows no lee.
    #[test]
    fn lee_ogg_con_opus_y_con_vorbis() {
        for (nombre, a, b) in [("tono.opus", 15_900, 16_350), ("tono.ogg", 15_800, 16_350)] {
            let y = leer(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/datos").join(nombre)).unwrap();
            assert!((a..=b).contains(&y.len()), "{nombre}: {}", y.len());
            // Cruces por cero: 440 por segundo, dos por vuelta.
            let medio = &y[4_000..12_000];
            let cruces = medio.windows(2).filter(|p| p[0].signum() != p[1].signum()).count();
            assert!((436..=444).contains(&cruces), "{nombre}: {cruces}");
            assert!(fuerza(medio) > 0.03, "{nombre}");
        }
        let d = tempfile::TempDir::new().unwrap();
        let r = d.path().join("cortada.opus");
        std::fs::write(&r, b"OggS y nada").unwrap();
        assert!(leer(&r).is_err());
    }
}
