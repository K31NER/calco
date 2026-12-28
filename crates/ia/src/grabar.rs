//! Graba lo que suena en el PC o lo que oye el micrófono, en mono y a 16 kHz.
//!
//! Cada fuente va en su hilo, para que nada se pierda mientras el modelo piensa. El sonido solo
//! está en memoria: no se escribe en el disco.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use calco_nucleo::captura::Quien;
use windows::Win32::{
    Foundation::{E_ACCESSDENIED, ERROR_NOT_FOUND},
    Media::Audio::*,
    System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree},
};

use crate::audio::HZ;

/// Cada cuánto se recoge lo grabado. Windows guarda hasta un segundo.
const CADA: Duration = Duration::from_millis(50);
const GUARDA: i64 = 10_000_000;
/// Cada cuánto se mira si el usuario cambió de altavoces o de micrófono.
const MIRAR: Duration = Duration::from_secs(2);
/// Lo que se busca otro dispositivo antes de rendirse.
const PACIENCIA: Duration = Duration::from_secs(10);
/// Lo que puede tardar en llegar el sonido sin que falte nada.
const MARGEN: Duration = Duration::from_millis(200);
/// Lo que se entrega de una vez: tras suspender el equipo puede haber horas de silencio.
const DE_UNA_VEZ: usize = 10 * HZ;

/// Algo que se graba.
pub trait Fuente {
    fn quien(&self) -> Quien;
    /// Lo nuevo, con los huecos rellenos de silencio. Vacío si no hay nada.
    fn sacar(&mut self) -> Result<Vec<f32>>;
    /// Al volver, lo anterior a la pausa ya se puede sacar.
    fn pausar(&mut self, si: bool);
}

/// Lleva la cuenta de lo que debería haber llegado. Cuando no suena nada, Windows no manda
/// nada, y sin rellenar ese hueco las horas no cuadrarían.
#[derive(Default)]
pub(crate) struct Reloj {
    pausado: Duration,
    /// Desde cuándo está en pausa.
    parado: Option<Duration>,
}

impl Reloj {
    fn pausar(&mut self, pasado: Duration) {
        self.parado.get_or_insert(pasado);
    }

    fn reanudar(&mut self, pasado: Duration) {
        if let Some(desde) = self.parado.take() {
            self.pausado += pasado.saturating_sub(desde);
        }
    }

    /// Muestras de silencio que hay que añadir. `pasado` cuenta desde que se empezó a grabar.
    pub fn faltan(&self, pasado: Duration, recibidas: u64) -> u64 {
        let grabado = self.parado.unwrap_or(pasado).saturating_sub(self.pausado + MARGEN);
        (grabado.as_millis() as u64 * HZ as u64 / 1000).saturating_sub(recibidas)
    }
}

enum Trozo {
    Sonido(Vec<f32>),
    Silencio(usize),
}

#[derive(Default)]
struct Cola {
    trozos: VecDeque<Trozo>,
    fallo: Option<String>,
}

impl Cola {
    fn callar(&mut self, n: usize) {
        match self.trozos.back_mut() {
            Some(Trozo::Silencio(m)) => *m += n,
            _ => self.trozos.push_back(Trozo::Silencio(n)),
        }
    }

    fn sacar(&mut self) -> Result<Vec<f32>> {
        let mut v = Vec::new();
        while v.len() < DE_UNA_VEZ {
            match self.trozos.pop_front() {
                Some(Trozo::Sonido(x)) => v.extend(x),
                Some(Trozo::Silencio(n)) => {
                    let caben = n.min(DE_UNA_VEZ - v.len());
                    v.resize(v.len() + caben, 0.0);
                    if n > caben {
                        self.trozos.push_front(Trozo::Silencio(n - caben));
                    }
                }
                None => break,
            }
        }
        match self.fallo.take_if(|_| v.is_empty()) {
            Some(e) => Err(anyhow!(e)),
            None => Ok(v),
        }
    }
}

type Orden = (bool, Sender<()>);

/// Una fuente grabándose en su hilo. Se cierra al soltarla.
pub struct Pista {
    quien: Quien,
    cola: Arc<Mutex<Cola>>,
    ordenes: Option<Sender<Orden>>,
    hilo: Option<JoinHandle<()>>,
}

impl Pista {
    /// Empieza a grabar. Vuelve cuando el sonido ya está abierto.
    pub fn abrir(quien: Quien) -> Result<Pista> {
        let cola = Arc::<Mutex<Cola>>::default();
        let ((ordenes, pedidas), (listo, espera)) = (mpsc::channel(), mpsc::channel());
        let c = cola.clone();
        let hilo = thread::Builder::new().name("grabar".into()).spawn(move || grabar(quien, &c, &pedidas, &listo))?;
        espera.recv().context("el hilo que graba no arrancó")??;
        Ok(Pista { quien, cola, ordenes: Some(ordenes), hilo: Some(hilo) })
    }
}

impl Fuente for Pista {
    fn quien(&self) -> Quien {
        self.quien
    }

    fn sacar(&mut self) -> Result<Vec<f32>> {
        cerrojo(&self.cola).sacar()
    }

    fn pausar(&mut self, si: bool) {
        let (hecho, espera) = mpsc::channel();
        if self.ordenes.as_ref().is_some_and(|o| o.send((si, hecho)).is_ok()) {
            // Al volver ya está en la cola todo lo de antes. Si el hilo acabó, no hay nada que esperar.
            let _ = espera.recv_timeout(Duration::from_secs(2));
        }
    }
}

impl Drop for Pista {
    fn drop(&mut self) {
        self.ordenes.take();
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

fn cerrojo(c: &Mutex<Cola>) -> MutexGuard<'_, Cola> {
    c.lock().unwrap_or_else(PoisonError::into_inner)
}

fn grabar(quien: Quien, cola: &Mutex<Cola>, ordenes: &Receiver<Orden>, listo: &Sender<Result<()>>) {
    unsafe {
        // Si ya estaba iniciado, no importa.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut g = match Grabador::abrir(quien) {
        Ok(g) => Some(g),
        Err(e) => return drop(listo.send(Err(explicar(quien, &e)))),
    };
    let _ = listo.send(Ok(()));
    let (inicio, mut reloj, mut recibidas) = (Instant::now(), Reloj::default(), 0);
    // Cuándo se miró el dispositivo por última vez y cuándo dejó de haber.
    let (mut mirado, mut perdido) = (inicio, None::<Instant>);
    loop {
        let orden = match reloj.parado {
            // En pausa no hay nada que hacer hasta la próxima orden.
            Some(_) => ordenes.recv().map_err(|_| RecvTimeoutError::Disconnected),
            None => ordenes.recv_timeout(CADA),
        };
        if matches!(orden, Err(RecvTimeoutError::Disconnected)) {
            return;
        }
        if reloj.parado.is_none() {
            let mut nuevas = Vec::new();
            if g.as_ref().is_some_and(|g| g.leer(&mut nuevas).is_err()) {
                g = None;
            }
            if mirado.elapsed() > if g.is_some() { MIRAR } else { MIRAR / 8 } {
                mirado = Instant::now();
                let cambio = match &g {
                    Some(g) => g.predeterminado().is_some_and(|id| id != g.id),
                    None => true,
                };
                // El de antes sigue hasta que el nuevo está listo.
                if cambio && let Ok(nuevo) = Grabador::abrir(quien) {
                    g = Some(nuevo);
                }
            }
            recibidas += nuevas.len() as u64;
            let faltan = reloj.faltan(inicio.elapsed(), recibidas);
            recibidas += faltan;
            let mut c = cerrojo(cola);
            if !nuevas.is_empty() {
                c.trozos.push_back(Trozo::Sonido(nuevas));
            }
            if faltan > 0 {
                c.callar(faltan as usize);
            }
            perdido = if g.is_some() { None } else { perdido.or_else(|| Some(Instant::now())) };
            if perdido.is_some_and(|p| p.elapsed() > PACIENCIA) {
                c.fallo = Some(match quien {
                    Quien::Pc => "El audio del PC dejó de estar disponible".into(),
                    Quien::Microfono => "El micrófono dejó de estar disponible".into(),
                });
                return;
            }
        }
        if let Ok((pausar, hecho)) = orden {
            let seguir = match (pausar, &g) {
                (true, Some(g)) => g.parar(),
                (false, Some(g)) => g.seguir(),
                (_, None) => Ok(()),
            };
            if seguir.is_err() {
                g = None;
            }
            if pausar {
                reloj.pausar(inicio.elapsed());
            } else {
                reloj.reanudar(inicio.elapsed());
            }
            let _ = hecho.send(());
        }
    }
}

/// Un dispositivo abierto. Solo sirve en el hilo que lo abrió.
struct Grabador {
    enumerador: IMMDeviceEnumerator,
    sentido: EDataFlow,
    id: String,
    cliente: IAudioClient,
    captura: IAudioCaptureClient,
}

impl Grabador {
    /// El dispositivo que Windows tenga como predeterminado, ya grabando.
    fn abrir(quien: Quien) -> windows::core::Result<Grabador> {
        // Lo que suena en el PC se graba por el otro extremo de los altavoces.
        let (sentido, bucle) = match quien {
            Quien::Pc => (eRender, AUDCLNT_STREAMFLAGS_LOOPBACK),
            Quien::Microfono => (eCapture, 0),
        };
        const DECIMALES: u16 = 3; // WAVE_FORMAT_IEEE_FLOAT
        let forma = WAVEFORMATEX {
            wFormatTag: DECIMALES,
            nChannels: 1,
            nSamplesPerSec: HZ as u32,
            nAvgBytesPerSec: HZ as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        unsafe {
            let enumerador: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let aparato = enumerador.GetDefaultAudioEndpoint(sentido, eConsole)?;
            let cliente: IAudioClient = aparato.Activate(CLSCTX_ALL, None)?;
            let como = bucle | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            cliente.Initialize(AUDCLNT_SHAREMODE_SHARED, como, GUARDA, 0, &forma, None)?;
            let captura = cliente.GetService()?;
            cliente.Start()?;
            Ok(Grabador { id: id(&aparato)?, enumerador, sentido, cliente, captura })
        }
    }

    /// Añade todo lo que haya llegado.
    fn leer(&self, a: &mut Vec<f32>) -> windows::core::Result<()> {
        unsafe {
            while self.captura.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut marcas) = (std::ptr::null_mut(), 0, 0);
                self.captura.GetBuffer(&mut p, &mut n, &mut marcas, None, None)?;
                if marcas & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                    a.resize(a.len() + n as usize, 0.0);
                } else {
                    a.extend_from_slice(std::slice::from_raw_parts(p.cast::<f32>(), n as usize));
                }
                self.captura.ReleaseBuffer(n)?;
            }
            Ok(())
        }
    }

    /// El dispositivo predeterminado de ahora; `None` si no hay.
    fn predeterminado(&self) -> Option<String> {
        unsafe { self.enumerador.GetDefaultAudioEndpoint(self.sentido, eConsole).and_then(|d| id(&d)).ok() }
    }

    /// Suelta el micrófono: Windows deja de enseñar que se está usando.
    fn parar(&self) -> windows::core::Result<()> {
        unsafe {
            self.cliente.Stop()?;
            self.cliente.Reset()
        }
    }

    fn seguir(&self) -> windows::core::Result<()> {
        unsafe { self.cliente.Start() }
    }
}

fn id(d: &IMMDevice) -> windows::core::Result<String> {
    unsafe {
        let p = d.GetId()?;
        let t = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0.cast()));
        Ok(t)
    }
}

fn explicar(quien: Quien, e: &windows::core::Error) -> anyhow::Error {
    let no_hay = e.code() == ERROR_NOT_FOUND.to_hresult();
    match quien {
        Quien::Microfono if e.code() == E_ACCESSDENIED => {
            anyhow!("Windows no deja usar el micrófono. Actívalo en Configuración, Privacidad y seguridad, Micrófono")
        }
        Quien::Microfono if no_hay => anyhow!("No hay ningún micrófono conectado"),
        Quien::Microfono => anyhow!("No se pudo abrir el micrófono: {}", e.message()),
        Quien::Pc if no_hay => anyhow!("No hay altavoces ni auriculares de los que grabar"),
        Quien::Pc => anyhow!("No se pudo grabar el audio del PC: {}", e.message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn el_reloj_sabe_cuanto_falta() {
        let mut r = Reloj::default();
        assert_eq!(r.faltan(10 * S, 0), 160_000 - 3_200);
        assert_eq!(r.faltan(10 * S, 160_000), 0);
        assert_eq!(r.faltan(10 * S, 160_000 - 3_100), 0, "un retraso pequeño no es un hueco");
        // Lo pausado no cuenta, ni durante la pausa ni después.
        r.pausar(10 * S);
        r.pausar(12 * S);
        assert_eq!(r.faltan(60 * S, 160_000), 0);
        r.reanudar(60 * S);
        r.reanudar(61 * S);
        assert_eq!(r.faltan(60 * S, 160_000), 0);
        assert_eq!(r.faltan(61 * S, 160_000), 16_000 - 3_200);
        assert_eq!(r.faltan(Duration::ZERO, 0), 0);
    }

    #[test]
    fn la_cola_guarda_el_orden_y_no_da_horas_de_golpe() {
        let mut c = Cola::default();
        c.callar(2);
        c.trozos.push_back(Trozo::Sonido(vec![1.0; 3]));
        c.callar(1);
        c.callar(1);
        assert_eq!(c.sacar().unwrap(), [0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0]);
        // Ocho horas suspendido.
        c.callar(8 * 3600 * HZ);
        c.fallo = Some("se fue".into());
        assert_eq!(c.sacar().unwrap().len(), DE_UNA_VEZ);
        c.trozos.clear();
        assert_eq!(c.sacar().unwrap_err().to_string(), "se fue", "antes se entrega lo que hubiera");
        assert!(c.sacar().unwrap().is_empty());
    }

    #[test]
    fn se_explica_por_que_no_se_puede() {
        let por = |q, c: windows::core::HRESULT| explicar(q, &c.into()).to_string();
        assert!(por(Quien::Microfono, E_ACCESSDENIED).contains("Privacidad y seguridad"));
        assert!(por(Quien::Microfono, ERROR_NOT_FOUND.to_hresult()).contains("ningún micrófono"));
        assert!(por(Quien::Pc, AUDCLNT_E_DEVICE_INVALIDATED).contains("audio del PC"));
    }

    /// Un tono bajo y corto por los altavoces: se graba lo que sale, y luego el silencio.
    #[test]
    #[ignore = "suena"]
    fn el_pc_se_oye() {
        let tono: Vec<f32> =
            (0..HZ).map(|i| 0.05 * (i as f32 / HZ as f32 * 440.0 * std::f32::consts::TAU).sin()).collect();
        let d = tempfile::TempDir::new().unwrap();
        let r = d.path().join("tono.wav");
        std::fs::write(&r, crate::voz::wav(&tono, HZ as u32)).unwrap();
        let mut p = Pista::abrir(Quien::Pc).unwrap();
        let todo = |p: &mut Pista| {
            let mut v = Vec::new();
            loop {
                let x = p.sacar().unwrap();
                if x.is_empty() {
                    return v;
                }
                v.extend(x);
            }
        };
        crate::sonido::reproducir(&r, 0.0, 1.0, &mut |_| {}).unwrap();
        thread::sleep(Duration::from_millis(300));
        let x = todo(&mut p);
        // Puede estar sonando otra cosa: se busca justo ese tono, y no uno cercano.
        let fuerza = |hz: f32| {
            let onda = |f: fn(f32) -> f32| {
                x.iter().enumerate().map(|(i, s)| s * f(i as f32 / HZ as f32 * hz * std::f32::consts::TAU)).sum::<f32>()
            };
            onda(f32::sin).hypot(onda(f32::cos)) / x.len() as f32
        };
        let (tono, otro) = (fuerza(440.0), fuerza(523.0));
        println!("{} muestras, {tono} a 440 Hz y {otro} a 523 Hz", x.len());
        assert!(tono > 5.0 * otro, "no se oyó el tono: ¿está el volumen a cero?");
        thread::sleep(3 * S);
        let n = todo(&mut p).len();
        println!("{n} muestras en 3 s callado");
        assert!((44_000..=52_000).contains(&n), "{n}");
        // En pausa no llega nada, y al seguir no aparece el hueco.
        p.pausar(true);
        let _ = todo(&mut p);
        thread::sleep(S);
        assert!(todo(&mut p).is_empty());
        p.pausar(false);
        thread::sleep(S);
        let n = todo(&mut p).len();
        assert!((9_000..=20_000).contains(&n), "{n}");
    }
}
