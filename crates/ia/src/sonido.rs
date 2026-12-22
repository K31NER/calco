//! Hace sonar un audio copiado, sin abrir ningún reproductor.

use std::{
    path::Path,
    sync::mpsc::{self, RecvTimeoutError},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, ensure};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        Core::MediaSource,
        Playback::{MediaPlayer, MediaPlayerFailedEventArgs},
    },
    Storage::{
        StorageFile,
        Streams::{DataWriter, InMemoryRandomAccessStream},
    },
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    core::HSTRING,
};

use crate::{audio, voz};

enum Aviso {
    Abierto,
    Acabo,
    Fallo(String),
}

/// `desde` va de 0 a 1, igual que lo que recibe `avance`. Vuelve cuando deja de sonar.
pub fn reproducir(ruta: &Path, desde: f32, volumen: f64, avance: &mut dyn FnMut(f32)) -> Result<()> {
    ensure!(ruta.is_file(), "El archivo ya no está en {}", ruta.display());
    unsafe {
        // Si ya estaba iniciado, no importa.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let fuente = fuente(ruta).context("No se pudo leer este audio")?;
    let r = MediaPlayer::new().context("Windows no tiene su reproductor")?;
    // Sin esto saldría en los controles multimedia de Windows.
    r.CommandManager()?.SetIsEnabled(false)?;
    r.SetVolume(volumen)?;
    let (manda, avisos) = mpsc::channel();
    let m = manda.clone();
    r.MediaOpened(&TypedEventHandler::new(move |_, _| {
        let _ = m.send(Aviso::Abierto);
        Ok(())
    }))?;
    let m = manda.clone();
    r.MediaEnded(&TypedEventHandler::new(move |_, _| {
        let _ = m.send(Aviso::Acabo);
        Ok(())
    }))?;
    r.MediaFailed(&TypedEventHandler::new(move |_, e: windows::core::Ref<MediaPlayerFailedEventArgs>| {
        let porque = e.as_ref().and_then(|e| e.ErrorMessage().ok()).unwrap_or_default();
        let _ = manda.send(Aviso::Fallo(porque.to_string().trim().to_owned()));
        Ok(())
    }))?;
    r.SetSource(&fuente)?;
    let sesion = r.PlaybackSession()?;
    let mut total = 0;
    let hecho = loop {
        match avisos.recv_timeout(Duration::from_millis(100)) {
            Ok(Aviso::Abierto) => {
                total = sesion.NaturalDuration()?.Duration;
                if desde > 0.0 {
                    let sitio = (total as f64 * f64::from(desde.min(1.0))) as i64;
                    sesion.SetPosition(TimeSpan { Duration: sitio })?;
                }
                r.Play()?;
            }
            Ok(Aviso::Acabo) => break Ok(()),
            Ok(Aviso::Fallo(e)) if e.is_empty() => break Err(anyhow!("Windows no puede reproducir este audio")),
            Ok(Aviso::Fallo(e)) => break Err(anyhow!("Windows no puede reproducir este audio: {e}")),
            Err(RecvTimeoutError::Timeout) if total > 0 => {
                avance((sesion.Position()?.Duration as f64 / total as f64).clamp(0.0, 1.0) as f32);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Err(anyhow!("Windows cerró su reproductor")),
        }
    };
    r.Close()?;
    hecho
}

/// Windows lee casi todo mientras suena. Lo que va en OGG se le da ya descifrado.
fn fuente(ruta: &Path) -> Result<MediaSource> {
    if !audio::es_ogg(ruta)? {
        let archivo = StorageFile::GetFileFromPathAsync(&HSTRING::from(ruta))?.join()?;
        return Ok(MediaSource::CreateFromStorageFile(&archivo)?);
    }
    let (muestras, hz) = audio::descifrar_ogg(ruta, 48_000)?;
    let flujo = InMemoryRandomAccessStream::new()?;
    let escribe = DataWriter::CreateDataWriter(&flujo)?;
    escribe.WriteBytes(&voz::wav(&muestras, hz as u32))?;
    escribe.StoreAsync()?.join()?;
    escribe.DetachStream()?;
    flujo.Seek(0)?;
    Ok(MediaSource::CreateFromStream(&flujo, &HSTRING::from("audio/wav"))?)
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, time::Instant};

    use super::*;

    fn dato(n: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/datos").join(n)
    }

    /// Sin volumen: las pruebas no hacen ruido.
    fn suena(ruta: &Path, desde: f32) -> (Vec<f32>, f32) {
        let (mut v, t) = (Vec::new(), Instant::now());
        reproducir(ruta, desde, 0.0, &mut |x| v.push(x)).unwrap();
        (v, t.elapsed().as_secs_f32())
    }

    #[test]
    fn suena_entero_y_dice_por_donde_va() {
        let d = tempfile::TempDir::new().unwrap();
        // Un nombre con lo que en una dirección web habría que escapar.
        let wav = d.path().join("Año 100% #1.wav");
        std::fs::write(&wav, crate::voz::wav(&[0.1; 16_000], 16_000)).unwrap();
        for r in [wav, dato("tono.opus"), dato("tono.ogg")] {
            let (v, t) = suena(&r, 0.0);
            assert!(v.len() >= 4 && v.is_sorted() && v.iter().all(|x| (0.0..=1.0).contains(x)), "{v:?}");
            assert!((0.8..6.0).contains(&t), "{}: {t} s", r.display());
        }
    }

    #[test]
    fn empieza_donde_se_le_dice() {
        let (v, _) = suena(&dato("tono.opus"), 0.6);
        assert!(v[0] >= 0.55, "{v:?}");
    }

    #[test]
    fn lo_que_no_es_audio_se_explica() {
        let d = tempfile::TempDir::new().unwrap();
        let r = d.path().join("nota.mp3");
        std::fs::write(&r, "esto no suena").unwrap();
        for r in [r, d.path().join("no está.mp3")] {
            let e = reproducir(&r, 0.0, 0.0, &mut |_| {}).unwrap_err();
            assert!(!format!("{e:#}").contains("por hacer"), "{e:#}");
        }
    }
}
