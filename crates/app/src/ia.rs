//! Habla con `calco-ia.exe`, que hace el trabajo pesado en otro proceso: se abre al usarlo y
//! se cierra, con toda su memoria, cuando lleva un rato sin nada que hacer.

use std::{
    fs::File,
    io::BufReader,
    os::windows::io::AsHandle,
    process::{ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use calco_nucleo::ia::{Peticion, Respuesta, enviar, recibir};

use crate::sistema::Jaula;

enum Orden {
    Pedir(u64, Peticion, Vec<u8>),
    Reposo(Duration),
}

/// Por dónde van las órdenes de un trabajo que no espera a que acabe para escuchar.
#[derive(Default)]
enum Canal {
    #[default]
    Cerrado,
    /// Aún no se le ha mandado el trabajo: se guardan.
    Esperando(Vec<Peticion>),
    Abierto(File),
}

#[derive(Default)]
struct Comun {
    /// Los pedidos hasta este número ya no interesan.
    cancelado: AtomicU64,
    /// El proceso abierto. Soltarlo lo cierra.
    proceso: Mutex<Option<Jaula>>,
    canal: Mutex<Canal>,
}

impl Comun {
    fn proceso(&self) -> MutexGuard<'_, Option<Jaula>> {
        self.proceso.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn canal(&self) -> MutexGuard<'_, Canal> {
        self.canal.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

type Cable = (ChildStdin, BufReader<ChildStdout>);

pub struct Ia {
    ordenes: Sender<Orden>,
    comun: Arc<Comun>,
}

impl Ia {
    /// `abrir` prepara el programa. `avisar` recibe, desde otro hilo, cada respuesta con el
    /// número de su pedido; de lo cancelado no llega nada más.
    pub fn nueva(
        abrir: impl Fn() -> Command + Send + 'static,
        reposo: Duration,
        avisar: impl Fn(u64, Respuesta) + Send + 'static,
    ) -> Result<Ia> {
        let (ordenes, cola) = mpsc::channel();
        let comun = Arc::new(Comun::default());
        let c = comun.clone();
        thread::Builder::new().name("ia".into()).spawn(move || {
            let (mut reposo, mut cable) = (reposo, None::<Cable>);
            loop {
                let orden = if cable.is_some() {
                    cola.recv_timeout(reposo)
                } else {
                    cola.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                match orden {
                    Ok(Orden::Reposo(t)) => reposo = t,
                    Ok(Orden::Pedir(n, p, adjunto)) => {
                        let vale = || n > c.cancelado.load(SeqCst);
                        let hecho = atender(&c, &mut cable, &abrir, &vale, &p, &adjunto, &|r| {
                            if vale() {
                                avisar(n, r);
                            }
                        });
                        if let Err(e) = hecho {
                            // A medias no se puede seguir hablando: la próxima vez, otro proceso.
                            cable = None;
                            *c.canal() = Canal::Cerrado;
                            c.proceso().take();
                            if vale() {
                                avisar(n, Respuesta::Fallo(format!("{e:#}")));
                            }
                        }
                    }
                    Err(e) => {
                        cable = None;
                        c.proceso().take();
                        if e == RecvTimeoutError::Disconnected {
                            break;
                        }
                    }
                }
            }
        })?;
        Ok(Ia { ordenes, comun })
    }

    /// Los números de los pedidos tienen que ir creciendo.
    pub fn pedir(&self, n: u64, p: Peticion, adjunto: Vec<u8>) {
        if matches!(p, Peticion::Capturar(_)) {
            *self.comun.canal() = Canal::Esperando(vec![]);
        }
        // El hilo solo acaba cuando se suelta esto.
        let _ = self.ordenes.send(Orden::Pedir(n, p, adjunto));
    }

    /// Una orden para la captura en marcha, sin esperar respuesta. Si ya acabó, no hace nada.
    pub fn ordenar(&self, p: Peticion) {
        match &mut *self.comun.canal() {
            Canal::Cerrado => {}
            Canal::Esperando(v) => v.push(p),
            // Si el proceso se cayó, lo dirá quien lee sus respuestas.
            Canal::Abierto(a) => drop(enviar(a, &p, &[])),
        }
    }

    pub fn cancelar(&self, n: u64) {
        self.comun.cancelado.store(n, SeqCst);
        self.comun.proceso().take();
    }

    pub fn reposo(&self, t: Duration) {
        let _ = self.ordenes.send(Orden::Reposo(t));
    }

    pub fn cargada(&self) -> bool {
        self.comun.proceso().is_some()
    }
}

impl Drop for Ia {
    fn drop(&mut self) {
        self.cancelar(u64::MAX);
    }
}

fn atender(
    c: &Comun,
    cable: &mut Option<Cable>,
    abrir: &dyn Fn() -> Command,
    vale: &dyn Fn() -> bool,
    p: &Peticion,
    adjunto: &[u8],
    avisar: &dyn Fn(Respuesta),
) -> Result<()> {
    const CERRADO: &str = "El motor de IA se cerró. Prueba otra vez";
    for intento in 0.. {
        let nuevo = {
            // Con el proceso apartado, cancelar espera: o no se abre, o se cierra después.
            let mut proceso = c.proceso();
            if !vale() {
                return Ok(());
            }
            let nuevo = proceso.is_none() || cable.is_none();
            if nuevo {
                let mut hijo = abrir()
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                    .context("No se pudo abrir calco-ia.exe, que debe estar junto a Calco")?;
                *proceso = Some(Jaula::de(&hijo)?);
                *cable = hijo.stdin.take().zip(hijo.stdout.take().map(BufReader::new));
            }
            nuevo
        };
        let (a, de) = cable.as_mut().context(CERRADO)?;
        let mandado = enviar(a, p, adjunto);
        // Si se cerró mientras no se usaba, se abre otro.
        if mandado.is_err() && !nuevo && intento == 0 {
            *cable = None;
            continue;
        }
        mandado.context(CERRADO)?;
        if matches!(p, Peticion::Capturar(_)) {
            let mut otro = File::from(a.as_handle().try_clone_to_owned()?);
            let mut canal = c.canal();
            if let Canal::Esperando(v) = &*canal {
                v.iter().try_for_each(|p| enviar(&mut otro, p, &[])).context(CERRADO)?;
            }
            *canal = Canal::Abierto(otro);
        }
        loop {
            let r = recibir::<Respuesta>(de).context(CERRADO)?.context(CERRADO)?.0;
            let fin = r.es_final();
            if fin {
                *c.canal() = Canal::Cerrado;
            }
            avisar(r);
            if fin {
                return Ok(());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::Receiver, time::Instant};

    use calco_nucleo::{
        captura::Escucha,
        ia::{Captura, Transcriptor},
    };
    use tempfile::TempDir;

    use super::*;

    const S: Duration = Duration::from_secs(1);

    /// Un `calco-ia` de mentira, que responde según el texto y dice qué proceso es.
    fn falsa(reposo: Duration) -> (TempDir, Ia, Receiver<(u64, Respuesta)>) {
        const GUION: &str = r#"
while ($null -ne ($l = [Console]::In.ReadLine())) {
    if ($l -match 'muere') { exit 1 }
    if ($l -match 'Capturar') {
        [Console]::Out.WriteLine('{"mensaje":"Grabando"}')
        while ($l -notmatch 'Parar') {
            $l = [Console]::In.ReadLine()
            $null = $l -match '"mensaje":("\w+")'
            [Console]::Out.WriteLine('{"mensaje":{"Aviso":' + $Matches[1] + '}}')
        }
        [Console]::Out.WriteLine('{"mensaje":{"Oido":{"quien":"Pc","inicio_ms":5,"texto":"hola"}}}')
        [Console]::Out.WriteLine('{"mensaje":"Hecho"}')
        continue
    }
    [Console]::Out.WriteLine('{"mensaje":{"Avance":0.5}}')
    if ($l -match 'tarda') { Start-Sleep 60 }
    [Console]::Out.WriteLine('{"mensaje":{"Texto":"' + $PID + '"}}')
    if ($l -match 'despide') { exit 0 }
}"#;
        let d = TempDir::new().unwrap();
        let guion = d.path().join("ia.ps1");
        std::fs::write(&guion, GUION).unwrap();
        let (a, de) = mpsc::channel();
        let abrir = move || {
            let mut c = crate::sistema::programa("powershell".as_ref());
            c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(&guion);
            c
        };
        let ia = Ia::nueva(abrir, reposo, move |n, r| drop(a.send((n, r)))).unwrap();
        (d, ia, de)
    }

    fn traducir(t: &str) -> Peticion {
        Peticion::Traducir { texto: t.into(), de: None, a: None }
    }

    fn texto(de: &Receiver<(u64, Respuesta)>, n: u64) -> String {
        assert_eq!(de.recv_timeout(20 * S).unwrap(), (n, Respuesta::Avance(0.5)));
        match de.recv_timeout(20 * S).unwrap() {
            (m, Respuesta::Texto(t)) if m == n => t,
            r => panic!("{r:?}"),
        }
    }

    fn esperar(que: impl Fn() -> bool) {
        let t = Instant::now();
        while !que() {
            assert!(t.elapsed() < 10 * S, "no ocurrió");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn se_queda_cargada_y_luego_se_suelta() {
        let (_d, ia, de) = falsa(60 * S);
        assert!(!ia.cargada());
        ia.pedir(1, traducir("a"), vec![]);
        let primero = texto(&de, 1);
        ia.pedir(2, traducir("b"), vec![]);
        assert_eq!(texto(&de, 2), primero, "el mismo proceso");
        assert!(ia.cargada());
        ia.reposo(Duration::from_millis(100));
        esperar(|| !ia.cargada());
        ia.pedir(3, traducir("c"), vec![]);
        assert_ne!(texto(&de, 3), primero);
    }

    #[test]
    fn lo_cancelado_se_calla_y_se_puede_seguir() {
        let (_d, ia, de) = falsa(60 * S);
        ia.pedir(1, traducir("tarda"), vec![]);
        assert_eq!(de.recv_timeout(20 * S).unwrap(), (1, Respuesta::Avance(0.5)));
        ia.cancelar(1);
        assert!(!ia.cargada());
        // Este se cancela antes de empezar.
        ia.pedir(2, traducir("x"), vec![]);
        ia.cancelar(2);
        ia.pedir(3, traducir("y"), vec![]);
        texto(&de, 3);
        assert!(de.try_recv().is_err());
    }

    #[test]
    fn si_se_cae_lo_dice_y_vuelve_a_abrirse() {
        let (_d, ia, de) = falsa(60 * S);
        ia.pedir(1, traducir("muere"), vec![]);
        let (n, r) = de.recv_timeout(20 * S).unwrap();
        assert!(n == 1 && matches!(&r, Respuesta::Fallo(e) if e.contains("se cerró")), "{r:?}");
        ia.pedir(2, traducir("despide"), vec![]);
        texto(&de, 2);
        // Se fue él solo mientras nadie le pedía nada.
        thread::sleep(S);
        ia.pedir(3, traducir("z"), vec![]);
        texto(&de, 3);
    }

    #[test]
    fn una_captura_recibe_ordenes_y_no_acaba_hasta_el_final() {
        let (_d, ia, de) = falsa(60 * S);
        ia.ordenar(Peticion::Parar); // Sin captura no hace nada.
        let c = Captura { escucha: Escucha::Pc, con: Transcriptor::Tiny, idioma: Some("es".into()), tope_s: None };
        ia.pedir(1, Peticion::Capturar(c), vec![]);
        // Antes de que se abra el proceso: no se pierde.
        ia.ordenar(Peticion::Pausar);
        let dice = || de.recv_timeout(20 * S).unwrap();
        assert_eq!(dice(), (1, Respuesta::Grabando));
        assert_eq!(dice(), (1, Respuesta::Aviso("Pausar".into())));
        ia.ordenar(Peticion::Reanudar);
        assert_eq!(dice(), (1, Respuesta::Aviso("Reanudar".into())));
        ia.ordenar(Peticion::Parar);
        assert_eq!(dice(), (1, Respuesta::Aviso("Parar".into())));
        assert!(matches!(dice(), (1, Respuesta::Oido(f)) if f.texto == "hola"));
        assert_eq!(dice(), (1, Respuesta::Hecho));
        ia.ordenar(Peticion::Parar);
        ia.pedir(2, traducir("a"), vec![]);
        texto(&de, 2);
    }

    #[test]
    fn sin_el_programa_se_explica() {
        let (a, de) = mpsc::channel();
        let ia = Ia::nueva(|| Command::new("C:/no/esta.exe"), S, move |n, r| drop(a.send((n, r)))).unwrap();
        ia.pedir(1, traducir("a"), vec![]);
        let (_, r) = de.recv_timeout(5 * S).unwrap();
        assert!(matches!(&r, Respuesta::Fallo(e) if e.contains("calco-ia.exe")), "{r:?}");
    }
}
