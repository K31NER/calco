//! Pasa a texto lo que suena mientras se graba.
//!
//! El modelo va en su hilo: así una pausa se cumple al momento aunque esté pensando, y se
//! graba mientras se carga.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use calco_nucleo::{
    captura::{Escucha, Frase, Quien},
    ia::{Peticion, Respuesta},
};

use crate::{
    audio::{HZ, tramos},
    grabar::Fuente,
};

/// Un modelo que entiende el sonido según llega.
pub trait Oyente {
    fn oir(&mut self, x: &[f32]) -> Result<Vec<Frase>>;
    /// Entiende lo que estuviera a medias. Después se puede seguir oyendo.
    fn acabar(&mut self) -> Result<Vec<Frase>>;
}

/// Lo que llega por la entrada: una petición y su adjunto.
pub type Orden = (Peticion, Vec<u8>);

/// Recibe los oyentes, uno por fuente, y no vuelve hasta que acaba la captura.
pub type Seguir<'a> = &'a mut dyn FnMut(Vec<Box<dyn Oyente + '_>>);

const PASO: Duration = Duration::from_millis(200);
/// Con esto por entender, lo siguiente espera en la fuente, donde el silencio no ocupa.
const ATASCO: usize = 4;

/// Las fuentes y, si falta alguna, por qué.
pub type Abiertas = (Vec<Box<dyn Fuente>>, Option<String>);

/// Abre lo que se pide. Si de las dos fuentes solo funciona una, sigue con ella y lo avisa.
pub fn fuentes(escucha: Escucha, abrir: impl Fn(Quien) -> Result<Box<dyn Fuente>>) -> Result<Abiertas> {
    let una = |q| Ok((vec![abrir(q)?], None));
    match escucha {
        Escucha::Pc => una(Quien::Pc),
        Escucha::Microfono => una(Quien::Microfono),
        Escucha::Ambos => match (abrir(Quien::Pc), abrir(Quien::Microfono)) {
            (Ok(a), Ok(b)) => Ok((vec![a, b], None)),
            (Ok(f), Err(e)) | (Err(e), Ok(f)) => {
                let aviso = sigue_con(&e, f.quien());
                Ok((vec![f], Some(aviso)))
            }
            (Err(e), Err(_)) => Err(e),
        },
    }
}

fn sigue_con(e: &anyhow::Error, queda: Quien) -> String {
    format!("{e:#}. Se sigue solo con {}", if queda == Quien::Pc { "el PC" } else { "el micrófono" })
}

enum Tarea {
    Oir(usize, Vec<f32>),
    Acabar,
}

/// Graba y transcribe hasta que llega `Parar`, se cierra la entrada o se llega al tope.
/// `cargar` abre el modelo, en otro hilo, y le da los oyentes a [`Seguir`].
pub fn capturar(
    tope_s: Option<u32>,
    fuentes: Vec<Box<dyn Fuente>>,
    cargar: impl FnOnce(Seguir) -> Result<()> + Send,
    ordenes: &Receiver<Orden>,
    decir: &mut dyn FnMut(Respuesta),
) -> Result<()> {
    let ((tareas, pedidas), (manda, vueltas)) = (mpsc::channel(), mpsc::channel());
    thread::scope(|s| {
        s.spawn(move || {
            let hecho = cargar(&mut |mut oyentes| {
                for t in &pedidas {
                    let frases = match t {
                        Tarea::Oir(i, x) => oyentes[i].oir(&x),
                        Tarea::Acabar => {
                            oyentes.iter_mut().map(|o| o.acabar()).collect::<Result<Vec<_>>>().map(|v| v.concat())
                        }
                    };
                    if manda.send(frases).is_err() {
                        break;
                    }
                }
            });
            if let Err(e) = hecho {
                let _ = manda.send(Err(e));
            }
        });
        let grabadas = vec![0; fuentes.len()];
        let fuentes = fuentes.into_iter().map(Some).collect();
        let mut m = Marcha { fuentes, grabadas, turno: 0, perdida: None, tareas, vueltas, pendientes: 0, decir };
        m.seguir(tope_s, ordenes)?;
        m.pausar(true);
        m.acabar()?;
        while m.pendientes > 0 {
            m.esperar()?;
        }
        m.perdida.take().map_or(Ok(()), Err)
    })
}

struct Marcha<'a> {
    /// `None` las que se perdieron por el camino.
    fuentes: Vec<Option<Box<dyn Fuente>>>,
    /// Muestras que se han sacado de cada una.
    grabadas: Vec<u64>,
    /// A cuál le toca.
    turno: usize,
    /// Por qué se perdió la última: ya no queda nada que grabar.
    perdida: Option<anyhow::Error>,
    tareas: Sender<Tarea>,
    vueltas: Receiver<Result<Vec<Frase>>>,
    /// Tareas que el modelo no ha terminado.
    pendientes: usize,
    decir: &'a mut dyn FnMut(Respuesta),
}

impl Marcha<'_> {
    fn seguir(&mut self, tope_s: Option<u32>, ordenes: &Receiver<Orden>) -> Result<()> {
        let tope = tope_s.map(|s| u64::from(s) * HZ as u64);
        let mut pausada = false;
        loop {
            let orden = if pausada && self.pendientes == 0 {
                ordenes.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                ordenes.recv_timeout(PASO)
            };
            match orden {
                Ok((Peticion::Pausar, _)) if !pausada => {
                    pausada = true;
                    self.pausar(true);
                    // Lo dicho hasta aquí se entiende ya: la pausa puede ser larga.
                    self.acabar()?;
                }
                Ok((Peticion::Reanudar, _)) if pausada => {
                    pausada = false;
                    self.pausar(false);
                }
                Ok((Peticion::Parar, _)) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                _ => {}
            }
            if !pausada {
                self.recoger(false)?;
            }
            while let Ok(v) = self.vueltas.try_recv() {
                self.contar(v)?;
            }
            let lleno = tope.is_some_and(|t| self.grabadas.iter().any(|g| *g >= t));
            if lleno || self.perdida.is_some() {
                return Ok(());
            }
        }
    }

    fn pausar(&mut self, si: bool) {
        for f in self.fuentes.iter_mut().flatten() {
            f.pausar(si);
        }
    }

    /// Lleva al modelo lo grabado: lo que quepa, o todo aunque haya que esperar.
    /// Un trozo de cada fuente por turno, para que ninguna acapare el modelo.
    fn recoger(&mut self, todo: bool) -> Result<()> {
        let n = self.fuentes.len();
        let mut vacias = 0;
        while vacias < n {
            if self.pendientes >= ATASCO * n {
                if !todo {
                    break;
                }
                self.esperar()?;
                continue;
            }
            let i = self.turno;
            self.turno = (i + 1) % n;
            match self.fuentes[i].as_mut().map(|f| f.sacar()) {
                Some(Ok(x)) if !x.is_empty() => {
                    vacias = 0;
                    self.grabadas[i] += x.len() as u64;
                    self.mandar(Tarea::Oir(i, x))?;
                }
                Some(Err(e)) => {
                    vacias += 1;
                    self.fuentes[i] = None;
                    match self.fuentes.iter().flatten().next() {
                        Some(otra) => (self.decir)(Respuesta::Aviso(sigue_con(&e, otra.quien()))),
                        None => self.perdida = Some(e),
                    }
                }
                _ => vacias += 1,
            }
        }
        Ok(())
    }

    fn acabar(&mut self) -> Result<()> {
        self.recoger(true)?;
        self.mandar(Tarea::Acabar)
    }

    fn mandar(&mut self, t: Tarea) -> Result<()> {
        if self.tareas.send(t).is_err() {
            // El hilo del modelo acabó: antes dejó dicho por qué.
            loop {
                self.esperar()?;
            }
        }
        self.pendientes += 1;
        Ok(())
    }

    fn esperar(&mut self) -> Result<()> {
        let v = self.vueltas.recv().context("el modelo dejó de responder")?;
        self.contar(v)
    }

    fn contar(&mut self, v: Result<Vec<Frase>>) -> Result<()> {
        let frases = v?;
        self.pendientes = self.pendientes.saturating_sub(1);
        for f in frases {
            if !f.texto.is_empty() {
                (self.decir)(Respuesta::Oido(f));
            }
        }
        Ok(())
    }
}

/// Para los modelos que no saben oír por trozos: se corta donde hay silencio.
pub struct PorTrozos<F> {
    quien: Quien,
    leer: F,
    x: Vec<f32>,
    /// Muestras que hubo antes de `x`.
    antes: u64,
}

impl<F: FnMut(&[f32]) -> Result<String>> PorTrozos<F> {
    const VENTANA: usize = HZ / 10;
    /// En segundos.
    const MAXIMO: usize = 20;

    pub fn nuevo(quien: Quien, leer: F) -> PorTrozos<F> {
        PorTrozos { quien, leer, x: Vec::new(), antes: 0 }
    }

    /// Cuántas décimas de segundo seguidas hay en silencio.
    fn mudas<'x>(v: impl Iterator<Item = &'x [f32]>) -> usize {
        // Por debajo de esto no hay voz: es el ruido de un micrófono normal.
        const RUIDO: f32 = 0.003;
        v.take_while(|x| x.iter().map(|s| s * s).sum::<f32>() < RUIDO * RUIDO * x.len() as f32).count()
    }

    fn quitar(&mut self, n: usize) -> Vec<f32> {
        self.antes += n as u64;
        self.x.drain(..n).collect()
    }

    fn entender(&mut self, n: usize) -> Result<Vec<Frase>> {
        let inicio_ms = self.antes * 1000 / HZ as u64;
        let trozo = self.quitar(n);
        if Self::mudas(trozo.chunks(Self::VENTANA)) == trozo.len().div_ceil(Self::VENTANA) {
            return Ok(vec![]);
        }
        let texto = (self.leer)(&trozo)?.trim().to_owned();
        Ok(vec![Frase { quien: self.quien, inicio_ms, texto }])
    }
}

impl<F: FnMut(&[f32]) -> Result<String>> Oyente for PorTrozos<F> {
    fn oir(&mut self, x: &[f32]) -> Result<Vec<Frase>> {
        self.x.extend_from_slice(x);
        // Lo callado del principio sobra, salvo un poco para no comerse la primera letra.
        let mudas = Self::mudas(self.x.chunks(Self::VENTANA));
        self.quitar(mudas.saturating_sub(2) * Self::VENTANA);
        let mut v = Vec::new();
        while self.x.len() > Self::MAXIMO * HZ {
            let n = tramos(&self.x, Self::MAXIMO)[0].len();
            v.extend(self.entender(n)?);
        }
        if self.x.len() > 2 * HZ && Self::mudas(self.x.rchunks_exact(Self::VENTANA)) >= 8 {
            v.extend(self.entender(self.x.len())?);
        }
        Ok(v)
    }

    fn acabar(&mut self) -> Result<Vec<Frase>> {
        self.entender(self.x.len())
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Instant};

    use anyhow::anyhow;

    use super::*;

    /// Da un trozo cada vez que se le pide; al acabarse, nada o un fallo.
    struct Lista {
        quien: Quien,
        trozos: Vec<Vec<f32>>,
        falla: bool,
        /// Trozos que aún no han sonado cuando se pausa.
        guarda: usize,
        pausas: Rc<RefCell<Vec<bool>>>,
    }

    impl Fuente for Lista {
        fn quien(&self) -> Quien {
            self.quien
        }
        fn sacar(&mut self) -> Result<Vec<f32>> {
            if self.pausas.borrow().last() == Some(&true) && self.trozos.len() <= self.guarda {
                return Ok(vec![]);
            }
            if self.trozos.is_empty() {
                return if self.falla { Err(anyhow!("se desenchufó")) } else { Ok(vec![]) };
            }
            Ok(self.trozos.remove(0))
        }
        fn pausar(&mut self, si: bool) {
            if !si {
                self.guarda = 0;
            }
            self.pausas.borrow_mut().push(si);
        }
    }

    fn lista(quien: Quien, trozos: usize) -> Lista {
        Lista { quien, trozos: vec![vec![0.5; HZ]; trozos], falla: false, guarda: 0, pausas: Rc::default() }
    }

    /// Dice cuántos segundos oyó cada vez que acaba.
    struct Cuenta(Quien, usize);

    impl Oyente for Cuenta {
        fn oir(&mut self, x: &[f32]) -> Result<Vec<Frase>> {
            self.1 += x.len();
            Ok(vec![])
        }
        fn acabar(&mut self) -> Result<Vec<Frase>> {
            let texto = format!("{} s", std::mem::take(&mut self.1) / HZ);
            Ok(vec![Frase { quien: self.0, inicio_ms: 0, texto }])
        }
    }

    fn probar(tope: Option<u32>, f: Vec<Lista>, ordenes: &[Peticion]) -> (Result<()>, Vec<Respuesta>, Receiver<Orden>) {
        let (manda, recibe) = mpsc::channel();
        for o in ordenes {
            manda.send((o.clone(), vec![])).unwrap();
        }
        // Que la entrada siga abierta mientras dura la prueba.
        std::mem::forget(manda);
        let quienes: Vec<_> = f.iter().map(|f| f.quien).collect();
        let mut dicho = vec![];
        let f = f.into_iter().map(|f| Box::new(f) as Box<dyn Fuente>).collect();
        let r = capturar(
            tope,
            f,
            move |seguir| {
                seguir(quienes.into_iter().map(|q| Box::new(Cuenta(q, 0)) as Box<dyn Oyente>).collect());
                Ok(())
            },
            &recibe,
            &mut |r| dicho.push(r),
        );
        (r, dicho, recibe)
    }

    fn dijo(quien: Quien, t: &str) -> Respuesta {
        Respuesta::Oido(Frase { quien, inicio_ms: 0, texto: t.into() })
    }

    #[test]
    fn al_parar_se_entiende_lo_que_quedaba() {
        let (r, dicho, sobra) = probar(None, vec![lista(Quien::Pc, 7)], &[Peticion::Parar, Peticion::Parar]);
        r.unwrap();
        assert_eq!(dicho, [dijo(Quien::Pc, "7 s")]);
        assert_eq!(sobra.try_iter().count(), 1, "el segundo Parar se queda sin usar");
    }

    #[test]
    fn en_pausa_no_llega_nada() {
        let f = Lista { guarda: 1, ..lista(Quien::Pc, 5) };
        let pausas = f.pausas.clone();
        let (r, dicho, _s) =
            probar(None, vec![f], &[Peticion::Pausar, Peticion::Pausar, Peticion::Reanudar, Peticion::Parar]);
        r.unwrap();
        assert_eq!(dicho, [dijo(Quien::Pc, "4 s"), dijo(Quien::Pc, "1 s")]);
        assert_eq!(*pausas.borrow(), [true, false, true]);
    }

    #[test]
    fn el_tope_y_la_entrada_cerrada_terminan() {
        let (r, dicho, _s) = probar(Some(3), vec![lista(Quien::Pc, 3)], &[]);
        r.unwrap();
        assert_eq!(dicho, [dijo(Quien::Pc, "3 s")]);
        let (manda, recibe) = mpsc::channel();
        drop(manda);
        let cargar = |seguir: Seguir| {
            seguir(vec![Box::new(Cuenta(Quien::Pc, 0))]);
            Ok(())
        };
        capturar(None, vec![Box::new(lista(Quien::Pc, 1))], cargar, &recibe, &mut |_| {}).unwrap();
    }

    #[test]
    fn si_falla_una_fuente_sigue_la_otra() {
        let mic = Lista { falla: true, ..lista(Quien::Microfono, 1) };
        let (r, dicho, _s) = probar(Some(2), vec![lista(Quien::Pc, 2), mic], &[]);
        r.unwrap();
        assert_eq!(dicho[0], Respuesta::Aviso("se desenchufó. Se sigue solo con el PC".into()));
        assert_eq!(dicho[1..], [dijo(Quien::Pc, "2 s"), dijo(Quien::Microfono, "1 s")]);
        // Si no queda ninguna, se dice por qué, después de entender lo que hubiera.
        let sola = Lista { falla: true, ..lista(Quien::Pc, 1) };
        let (r, dicho, _s) = probar(None, vec![sola], &[]);
        assert_eq!(r.unwrap_err().to_string(), "se desenchufó");
        assert_eq!(dicho, [dijo(Quien::Pc, "1 s")]);
    }

    /// Con mucho atrasado en las dos, ninguna acapara el modelo.
    #[test]
    fn las_fuentes_se_turnan() {
        let f = |q| Lista { guarda: 60, ..lista(q, 60) };
        let (r, dicho, _s) = probar(Some(30), vec![f(Quien::Pc), f(Quien::Microfono)], &[]);
        r.unwrap();
        let segundos: Vec<i32> = dicho
            .iter()
            .map(|r| match r {
                Respuesta::Oido(f) => f.texto.trim_end_matches(" s").parse().unwrap(),
                r => panic!("{r:?}"),
            })
            .collect();
        assert!(segundos[0].min(segundos[1]) >= 29, "{segundos:?}");
    }

    #[test]
    fn se_abre_lo_que_se_puede() {
        let con = |escucha, mal: &'static [Quien]| {
            fuentes(escucha, move |q| {
                if mal.contains(&q) { Err(anyhow!("no va")) } else { Ok(Box::new(lista(q, 0)) as Box<dyn Fuente>) }
            })
            .map(|(f, a)| (f.iter().map(|f| f.quien()).collect::<Vec<_>>(), a))
        };
        use Quien::*;
        assert_eq!(con(Escucha::Ambos, &[]).unwrap(), (vec![Pc, Microfono], None));
        let aviso = |t: &str| Some(t.to_string());
        assert_eq!(con(Escucha::Ambos, &[Microfono]).unwrap(), (vec![Pc], aviso("no va. Se sigue solo con el PC")));
        assert_eq!(con(Escucha::Ambos, &[Pc]).unwrap().0, [Microfono]);
        assert!(con(Escucha::Microfono, &[Microfono]).is_err() && con(Escucha::Ambos, &[Pc, Microfono]).is_err());
    }

    #[test]
    fn si_el_modelo_no_carga_se_dice() {
        let (_manda, recibe) = mpsc::channel();
        let r =
            capturar(None, vec![Box::new(lista(Quien::Pc, 90))], |_| Err(anyhow!("modelo roto")), &recibe, &mut |_| {});
        assert_eq!(r.unwrap_err().to_string(), "modelo roto");
    }

    /// La pausa no espera a que el modelo termine de pensar.
    #[test]
    fn la_pausa_se_cumple_al_momento() {
        struct Lento;
        impl Oyente for Lento {
            fn oir(&mut self, _: &[f32]) -> Result<Vec<Frase>> {
                thread::sleep(Duration::from_millis(400));
                Ok(vec![])
            }
            fn acabar(&mut self) -> Result<Vec<Frase>> {
                Ok(vec![])
            }
        }
        struct Avisa(Instant, Sender<Duration>, usize);
        impl Fuente for Avisa {
            fn quien(&self) -> Quien {
                Quien::Pc
            }
            fn sacar(&mut self) -> Result<Vec<f32>> {
                self.2 += 1;
                Ok(if self.2 < 3 { vec![0.0; 100] } else { vec![] })
            }
            fn pausar(&mut self, _: bool) {
                let _ = self.1.send(self.0.elapsed());
            }
        }
        let ((manda, recibe), (t, cuando)) = (mpsc::channel(), mpsc::channel());
        let hilo = thread::spawn(move || {
            thread::sleep(Duration::from_millis(250));
            manda.send((Peticion::Pausar, vec![])).unwrap();
            thread::sleep(Duration::from_millis(50));
            manda.send((Peticion::Parar, vec![])).unwrap();
            thread::sleep(Duration::from_secs(1));
        });
        let cargar = |seguir: Seguir| {
            seguir(vec![Box::new(Lento)]);
            Ok(())
        };
        capturar(None, vec![Box::new(Avisa(Instant::now(), t, 0))], cargar, &recibe, &mut |_| {}).unwrap();
        let t = cuando.recv().unwrap();
        assert!(t < Duration::from_millis(400), "{t:?}");
        hilo.join().unwrap();
    }

    #[test]
    fn por_trozos_corta_en_los_silencios_y_sabe_la_hora() {
        let mut o = PorTrozos::nuevo(Quien::Pc, |x| Ok(format!("{:.1}", x.len() as f32 / HZ as f32)));
        let (voz, nada) = (|s: usize| vec![0.2; s * HZ], |s: usize| vec![0.0; s * HZ]);
        assert!(o.oir(&nada(30)).unwrap().is_empty(), "el silencio no se transcribe");
        assert!(o.x.len() <= HZ, "ni se guarda");
        assert!(o.oir(&voz(3)).unwrap().is_empty());
        let f = o.oir(&nada(1)).unwrap();
        assert_eq!((f.len(), f[0].inicio_ms, f[0].texto.as_str()), (1, 29_800, "4.2"));
        // Sin ningún silencio, a los 20 segundos.
        let f: Vec<_> = (0..25).flat_map(|_| o.oir(&voz(1)).unwrap()).collect();
        assert_eq!((f.len(), f[0].inicio_ms), (1, 34_000));
        let resto = o.acabar().unwrap();
        assert!(resto[0].inicio_ms > 48_000 && resto[0].inicio_ms < 54_100, "{resto:?}");
        assert!(o.acabar().unwrap().is_empty());
    }

    fn procesador() -> Duration {
        use windows::Win32::{
            Foundation::FILETIME,
            System::Threading::{GetCurrentProcess, GetProcessTimes},
        };
        let mut t = [FILETIME::default(); 4];
        let [a, b, nucleo, usuario] = &mut t;
        unsafe { GetProcessTimes(GetCurrentProcess(), a, b, nucleo, usuario) }.unwrap();
        let largo = |f: FILETIME| u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime);
        Duration::from_nanos((largo(t[2]) + largo(t[3])) * 100)
    }

    /// Tres minutos según irían llegando. Sola, porque mide el procesador del programa entero.
    #[test]
    #[ignore = "necesita los modelos"]
    fn tres_minutos_gastan_poco() {
        let de = |v: &str| std::path::PathBuf::from(std::env::var_os(v).unwrap());
        let voz = crate::audio::leer(&de("CALCO_MUESTRAS").join("voz.wav")).unwrap();
        let x: Vec<f32> = voz.iter().copied().cycle().take(180 * HZ).collect();
        let t = crate::tiny::Tiny::abrir(&de("CALCO_MODELOS"), "es").unwrap().sin_parrafos().unwrap();
        let mut o = t.en_directo("es", Quien::Pc);
        let antes = procesador();
        let (mut frases, mut retraso) = (vec![], 0);
        for (i, trozo) in x.chunks(HZ / 5).enumerate() {
            for f in o.oir(trozo).unwrap() {
                retraso = retraso.max((i as u64 + 1) * 200 - f.inicio_ms);
                frases.push(f);
            }
        }
        frases.extend(o.acabar().unwrap());
        let gasto = procesador() - antes;
        for f in frases.iter().take(6) {
            println!("{:>6} {}", f.inicio_ms, f.texto);
        }
        println!("{} frases, {gasto:?} de procesador, {retraso} ms como mucho en salir", frases.len());
        assert!(gasto < Duration::from_secs(15), "{gasto:?}");
        assert!(frases.is_sorted_by_key(|f| f.inicio_ms));
        assert!(frases.last().unwrap().inicio_ms > 150_000);
        // Tras acabar se puede seguir, y la hora también sigue.
        let otra: Vec<_> = o.oir(&voz).unwrap().into_iter().chain(o.acabar().unwrap()).collect();
        assert!(otra[0].inicio_ms >= 180_000 && !otra[0].texto.is_empty(), "{otra:?}");
    }

    fn memoria() -> usize {
        use windows::Win32::System::{
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::GetCurrentProcess,
        };
        let mut m = PROCESS_MEMORY_COUNTERS::default();
        unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut m, size_of_val(&m) as u32) }.unwrap();
        m.PagefileUsage / 1024 / 1024
    }

    /// Media hora de reunión, con dos fuentes falsas y una pausa, tan deprisa como se pueda.
    #[test]
    #[ignore = "necesita los modelos"]
    fn media_hora_cuadra_y_no_crece() {
        struct Cinta(Quien, std::sync::Arc<Vec<f32>>, usize, bool);
        impl Fuente for Cinta {
            fn quien(&self) -> Quien {
                self.0
            }
            fn sacar(&mut self) -> Result<Vec<f32>> {
                if self.3 {
                    return Ok(vec![]);
                }
                self.2 += HZ;
                Ok((self.2 - HZ..self.2).map(|i| self.1[i % self.1.len()]).collect())
            }
            fn pausar(&mut self, si: bool) {
                self.3 = si;
            }
        }
        let de = |v: &str| std::path::PathBuf::from(std::env::var_os(v).unwrap());
        let mut voz = crate::audio::leer(&de("CALCO_MUESTRAS").join("voz.wav")).unwrap();
        // Una vuelta cada 30 segundos justos.
        voz.resize(30 * HZ, 0.0);
        let (voz, modelos) = (std::sync::Arc::new(voz), de("CALCO_MODELOS"));
        let fuentes =
            [Quien::Pc, Quien::Microfono].map(|q| Box::new(Cinta(q, voz.clone(), 0, false)) as Box<dyn Fuente>);
        let (manda, recibe) = mpsc::channel();
        thread::spawn(move || {
            for (s, o) in [(20, Peticion::Pausar), (2, Peticion::Reanudar), (3600, Peticion::Parar)] {
                thread::sleep(Duration::from_secs(s));
                let _ = manda.send((o, vec![]));
            }
        });
        let cargar = |seguir: Seguir| {
            let t = crate::tiny::Tiny::abrir(&modelos, "es")?.sin_parrafos()?;
            seguir(vec![Box::new(t.en_directo("es", Quien::Pc)), Box::new(t.en_directo("es", Quien::Microfono))]);
            Ok(())
        };
        let (mut frases, mut usada) = (vec![], vec![]);
        capturar(Some(1800), fuentes.into(), cargar, &recibe, &mut |r| {
            let Respuesta::Oido(f) = r else { panic!("{r:?}") };
            if f.inicio_ms / 300_000 >= usada.len() as u64 {
                usada.push(memoria());
            }
            frases.push(f);
        })
        .unwrap();
        println!("{} frases; MB cada 5 minutos: {usada:?}", frases.len());
        for q in [Quien::Pc, Quien::Microfono] {
            // La primera de cada vuelta cae siempre en el mismo sitio.
            let primeras: Vec<_> = (0..60)
                .filter_map(|v| frases.iter().find(|f| f.quien == q && f.inicio_ms / 30_000 == v))
                .map(|f| f.inicio_ms % 30_000)
                .collect();
            println!("{q:?}: {primeras:?}");
            assert_eq!(primeras.len(), 60);
            let fuera = primeras.iter().filter(|p| p.abs_diff(primeras[0]) > 1000).count();
            assert!(fuera <= 2, "solo puede moverse la vuelta de la pausa");
        }
        assert!(usada.len() == 6 && usada[5] < usada[1] + 50, "{usada:?}");
    }
}
