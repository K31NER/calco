//! La captura en marcha: otro `calco-ia` graba y entiende; aquí se junta lo que dice y se guarda.
//!
//! Nada de esto existe hasta que se empieza a capturar, y se suelta al acabar.

use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use calco_nucleo::{
    archivo,
    captura::{AjustesCaptura, Escucha, Frase, Modo, Momento, Reunion, nombre_valido, ruta_libre},
    ia::{Captura as Pedido, Peticion, Respuesta, Transcriptor},
};
use slint::{ComponentHandle, Timer, TimerMode};

use super::{
    App, ayudas, en_la_ventana,
    flotante::{Estado, Flotante},
};
use crate::{ia::Ia, pegar, portapapeles, sistema, ui};

/// Lo que se espera antes de copiar, para que lo último que copió el usuario llegue a su lista.
const CORTESIA: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fase {
    #[default]
    Nada,
    Preparando,
    Grabando,
    Pausada,
    Terminando,
}

#[derive(Default)]
pub(super) struct Captura {
    marcha: RefCell<Option<Marcha>>,
    /// El que se escribió para la próxima reunión.
    nombre: RefCell<String>,
    /// El indicador o el marcador. Después, el aviso del final.
    flotante: RefCell<Option<Rc<Flotante>>>,
    /// Lo que «Abrir» abre.
    ultima: RefCell<Option<PathBuf>>,
    /// Cuándo quitar el aviso del final.
    fin: Timer,
}

struct Marcha {
    ia: Ia,
    dichos: Receiver<Respuesta>,
    fase: Fase,
    crono: Crono,
    ajustes: AjustesCaptura,
    /// Modelo e idioma, como se escriben en la reunión.
    con: (String, String),
    /// Lo oído para el portapapeles, por orden.
    oido: Vec<Frase>,
    reunion: Option<EnArchivo>,
    /// Cuándo se pidió parar.
    fin: Option<Momento>,
    /// Lo último que se entendió, o un aviso.
    ultimo: String,
    /// Solo corre mientras se graba.
    reloj: Timer,
}

struct EnArchivo {
    reunion: Reunion,
    archivo: Archivo,
    guardado: Instant,
}

/// Cuánto se lleva grabado, sin las pausas.
#[derive(Default)]
struct Crono {
    antes: Duration,
    desde: Option<Instant>,
}

impl Crono {
    fn seguir(&mut self) {
        self.desde.get_or_insert_with(Instant::now);
    }

    fn parar(&mut self) {
        self.antes = self.van();
        self.desde = None;
    }

    fn van(&self) -> Duration {
        self.antes + self.desde.map_or(Duration::ZERO, |d| d.elapsed())
    }
}

/// «1:24» o «1:02:03».
pub(crate) fn reloj(d: Duration) -> String {
    let s = d.as_secs();
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// El `.md` de una reunión. No pisa lo que otro programa haya escrito en él.
pub(crate) struct Archivo {
    ruta: PathBuf,
    /// Lo que se dejó escrito la última vez.
    puesto: String,
}

impl Archivo {
    pub fn crear(ruta: PathBuf) -> Result<Archivo> {
        fs::File::create_new(&ruta).with_context(|| format!("No se pudo crear {}", ruta.display()))?;
        Ok(Archivo { ruta, puesto: String::new() })
    }

    /// Lo escribe entero. Devuelve la ruta nueva si hubo que seguir en otro archivo.
    pub fn guardar(&mut self, texto: &str) -> Result<Option<PathBuf>> {
        let ocupado = || format!("No se pudo guardar {}", self.ruta.display());
        let cambiado = match fs::read(&self.ruta) {
            Ok(b) => b != self.puesto.as_bytes(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e).with_context(ocupado),
        };
        let nueva = cambiado.then(|| {
            let nombre = self.ruta.file_stem().unwrap_or_default().to_string_lossy();
            ruta_libre(self.ruta.parent().unwrap_or(Path::new("")), Some(&nombre), sistema::momento().fecha)
        });
        let ruta = nueva.as_ref().unwrap_or(&self.ruta);
        if let Err(e) = archivo::escribir(ruta, texto.as_bytes()) {
            let mut temporal = ruta.as_os_str().to_owned();
            temporal.push(".nuevo");
            let _ = fs::remove_file(temporal);
            return Err(e).with_context(ocupado);
        }
        self.puesto = texto.into();
        if let Some(n) = &nueva {
            self.ruta = n.clone();
        }
        Ok(nueva)
    }

    fn nombre(&self) -> String {
        self.ruta.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// Las frases por la hora en que se dijeron, en un solo párrafo.
fn junto(mut frases: Vec<Frase>) -> String {
    frases.sort_by_key(|f| f.inicio_ms);
    let v: Vec<_> = frases.iter().map(|f| f.texto.trim()).filter(|t| !t.is_empty()).collect();
    v.join(" ")
}

/// Dónde va la reunión, y si hubo que cambiarlo.
fn carpeta_de_reuniones(a: &AjustesCaptura, escritorio: Option<PathBuf>) -> Result<(PathBuf, Option<String>)> {
    match &a.carpeta {
        Some(c) if c.is_dir() => return Ok((c.clone(), None)),
        _ => {}
    }
    let e = escritorio.filter(|e| e.is_dir()).context("No hay dónde guardar la reunión: el Escritorio no está")?;
    let aviso = a.carpeta.as_ref().map(|c| {
        let nombre = c.file_name().unwrap_or(c.as_os_str()).to_string_lossy();
        format!("La carpeta «{nombre}» ya no está: la reunión se guarda en el Escritorio")
    });
    Ok((e, aviso))
}

/// Cómo acabó, para contarlo.
struct Final {
    bien: bool,
    /// Lo que hay que copiar.
    texto: String,
    /// Dónde quedó la reunión.
    ruta: Option<PathBuf>,
    aviso: String,
}

impl App {
    pub(super) fn conectar_captura(self: &Rc<Self>) {
        let c = self.ui.global::<ui::Captura>();
        let app = self.clone();
        c.on_abrir(move || app.abrir_hoja_de_captura());
        let app = self.clone();
        c.on_empezar(move || app.empezar_captura(&app.ui.global::<ui::Captura>().get_nombre()));
        let app = self.clone();
        c.on_pausar(move || app.pausar_captura());
        let app = self.clone();
        c.on_parar(move || app.parar_captura());
        let app = self.clone();
        self.ui.global::<ui::Opciones>().on_captura_elegir_carpeta(move || {
            let ahora = app.ajustes.borrow().captura.carpeta.clone().or_else(sistema::escritorio);
            app.elegir_carpeta_para("captura-carpeta", "Dónde guardar las reuniones", ahora);
        });
    }

    pub fn fase(&self) -> Fase {
        self.captura.marcha.borrow().as_ref().map_or(Fase::Nada, |m| m.fase)
    }

    fn abrir_hoja_de_captura(&self) {
        if self.fase() == Fase::Nada {
            self.poner_nombre_libre();
            self.ui.global::<ui::Captura>().set_hoja(true);
        }
    }

    /// El que tendrá la reunión si no se escribe otro.
    pub(super) fn poner_nombre_libre(&self) {
        let donde = carpeta_de_reuniones(&self.ajustes.borrow().captura, sistema::escritorio());
        let ruta = ruta_libre(&donde.map(|d| d.0).unwrap_or_default(), None, sistema::momento().fecha);
        let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        self.ui.global::<ui::Captura>().set_nombre_libre(nombre.into());
    }

    /// Empieza o, si falta el modelo, lo ofrece y empieza al tenerlo.
    pub fn empezar_captura(&self, nombre: &str) {
        if self.fase() != Fase::Nada {
            return;
        }
        self.captura.nombre.replace(nombre.into());
        let pedido = {
            let a = self.ajustes.borrow();
            let tope_s = (a.captura.modo == Modo::Portapapeles).then(|| 60 * u32::from(a.captura.tope));
            Pedido { escucha: a.captura.escucha(), con: a.transcriptor, idioma: a.idioma.clone(), tope_s }
        };
        self.preparar_captura(pedido);
    }

    /// Con los modelos ya descargados.
    pub(super) fn grabar(&self, p: Pedido) {
        if self.fase() != Fase::Nada {
            return;
        }
        let ajustes = self.ajustes.borrow().captura.clone();
        let nombre = |i: &str| p.con.idiomas().iter().find(|x| x.codigo == i).map(|x| x.nombre.to_lowercase());
        let con = (
            match p.con {
                Transcriptor::Tiny => "TinyASR",
                Transcriptor::Whistle => "Whistle",
                Transcriptor::Cohere => "Cohere Nano",
            }
            .into(),
            p.idioma.as_deref().and_then(nombre).unwrap_or_else(|| "idioma automático".into()),
        );
        let hecho = (|| {
            if ajustes.modo == Modo::Reunion {
                // Mejor saberlo antes de empezar.
                carpeta_de_reuniones(&ajustes, sistema::escritorio())?;
            }
            let (manda, dichos) = mpsc::channel();
            let ia = Ia::nueva(ayudas::programa(self.ayudas.modelos())?, Duration::from_secs(60), move |_, r| {
                if manda.send(r).is_ok() {
                    en_la_ventana(|app| app.atender_captura());
                }
            })?;
            ia.pedir(1, Peticion::Capturar(p), Vec::new());
            anyhow::Ok((ia, dichos))
        })();
        let (ia, dichos) = match hecho {
            Ok(x) => x,
            Err(e) => return self.contar(format!("{e:#}")),
        };
        self.captura.marcha.replace(Some(Marcha {
            ia,
            dichos,
            fase: Fase::Preparando,
            crono: Crono::default(),
            ajustes,
            con,
            oido: Vec::new(),
            reunion: None,
            fin: None,
            ultimo: String::new(),
            reloj: Timer::default(),
        }));
        let c = self.ui.global::<ui::Captura>();
        c.set_hoja(false);
        c.set_nombre("".into());
        self.pintar_captura();
        // El foco vuelve a donde estaba: ahí se sigue trabajando mientras graba.
        self.con_foco.set(false);
        pegar::volver(self.destino.get());
        self.cerrar();
        self.mostrar_flotante(self.ajustes.borrow().captura.marcador);
    }

    /// El marcador o el indicador, según se pida.
    pub(super) fn mostrar_flotante(&self, marcador: bool) {
        let Some(reunion) = self.captura.marcha.borrow().as_ref().map(|m| m.ajustes.modo == Modo::Reunion) else {
            return;
        };
        self.captura.fin.stop();
        let a = self.ajustes.borrow();
        let nuevo = if marcador { Flotante::marcador(&a, reunion) } else { Flotante::indicador(&a) };
        drop(a);
        match nuevo {
            Ok(f) => drop(self.captura.flotante.replace(Some(f))),
            Err(e) => {
                // No se graba sin que se vea.
                self.captura.marcha.take();
                self.contar(format!("No se pudo enseñar la grabación, así que no se graba: {e:#}"));
            }
        }
        self.pintar_captura();
    }

    pub(super) fn recordar_marcador(&self, sitio: f32) {
        self.ajustes.borrow_mut().captura.sitio = Some(sitio);
        self.guardar_ajustes();
    }

    pub(super) fn abrir_reunion(&self) {
        if let Some(r) = self.captura.ultima.take() {
            sistema::abrir_archivo(&r);
        }
        self.captura.flotante.take();
    }

    /// Si cambian los ajustes mientras se ve.
    pub(super) fn tenir_flotante(&self) {
        if let Some(f) = &*self.captura.flotante.borrow() {
            f.tenir(&self.ajustes.borrow());
        }
    }

    pub(super) fn soltar_flotante(&self) {
        self.captura.fin.stop();
        self.captura.flotante.take();
    }

    /// Atiende lo que haya mandado `calco-ia`.
    fn atender_captura(&self) {
        loop {
            // La lista no puede seguir prestada mientras se atiende.
            let r = self.captura.marcha.borrow().as_ref().and_then(|m| m.dichos.try_recv().ok());
            match r {
                Some(Respuesta::Fallo(e)) => return self.entregar_captura(Some(e)),
                Some(r) if r.es_final() => return self.entregar_captura(None),
                Some(r) => self.oir(r),
                None => return self.pintar_captura(),
            }
        }
    }

    /// Lo que llega mientras dura.
    fn oir(&self, r: Respuesta) {
        match r {
            Respuesta::Grabando => self.ya_graba(),
            Respuesta::Oido(f) => {
                let guardar = {
                    let mut m = self.captura.marcha.borrow_mut();
                    let Some(m) = m.as_mut() else { return };
                    m.ultimo = f.texto.clone();
                    match &mut m.reunion {
                        Some(r) => r.reunion.oir(f),
                        None => m.oido.push(f),
                    }
                    // Con el reloj parado, nadie más lo guardaría.
                    m.fase == Fase::Pausada
                };
                if guardar {
                    self.guardar_reunion();
                }
            }
            Respuesta::Aviso(t) => self.avisar_captura(t),
            _ => {}
        }
    }

    fn ya_graba(&self) {
        let (hecho, aviso) = {
            let mut m = self.captura.marcha.borrow_mut();
            let Some(m) = m.as_mut() else { return };
            m.crono.seguir();
            if m.fase == Fase::Preparando {
                m.fase = Fase::Grabando;
                m.reloj.start(TimerMode::Repeated, Duration::from_secs(1), || en_la_ventana(|app| app.tic()));
            }
            if m.ajustes.modo == Modo::Portapapeles {
                return;
            }
            let ahora = sistema::momento();
            let nombre = nombre_valido(&self.captura.nombre.take());
            let crear = |c: &Path| Archivo::crear(ruta_libre(c, nombre.as_deref(), ahora.fecha));
            let hecho = carpeta_de_reuniones(&m.ajustes, sistema::escritorio()).and_then(|(c, aviso)| {
                match (crear(&c), sistema::escritorio()) {
                    (Ok(a), _) => Ok((a, aviso)),
                    (Err(e), Some(mesa)) if mesa != c => {
                        Ok((crear(&mesa)?, Some(format!("{e:#}. La reunión se guarda en el Escritorio"))))
                    }
                    (Err(e), _) => Err(e),
                }
            });
            match hecho {
                Ok((archivo, aviso)) => {
                    let separar = m.ajustes.escucha_reunion == Escucha::Ambos;
                    let reunion = Reunion::nueva(archivo.nombre(), ahora, &m.con.0, &m.con.1, separar);
                    m.reunion = Some(EnArchivo { reunion, archivo, guardado: Instant::now() });
                    (Ok(()), aviso)
                }
                Err(e) => (Err(e), None),
            }
        };
        if let Err(e) = hecho {
            // Sin archivo no hay reunión que grabar.
            self.captura.marcha.take();
            return self.contar_captura(format!("{e:#}"), false, None);
        }
        self.guardar_reunion();
        if let Some(a) = aviso {
            self.avisar_captura(a);
        }
    }

    /// Cada segundo mientras se graba.
    fn tic(&self) {
        let guardar = match &mut *self.captura.marcha.borrow_mut() {
            Some(m) if m.fase == Fase::Grabando => {
                let tope = Duration::from_secs(60 * u64::from(m.ajustes.tope));
                if m.ajustes.modo == Modo::Portapapeles && m.crono.van() >= tope {
                    // `calco-ia` para solo; aquí se deja de contar.
                    m.fase = Fase::Terminando;
                    m.crono = Crono { antes: tope, desde: None };
                    m.reloj.stop();
                }
                let cada = Duration::from_secs(m.ajustes.cada.into());
                m.reunion.as_ref().is_some_and(|r| r.guardado.elapsed() >= cada)
            }
            _ => return,
        };
        if guardar {
            self.guardar_reunion();
        }
        self.pintar_captura();
    }

    /// Pausa o sigue. Solo en una reunión.
    pub fn pausar_captura(&self) {
        {
            let mut m = self.captura.marcha.borrow_mut();
            let Some(m) = m.as_mut() else { return };
            let Some(r) = &mut m.reunion else { return };
            match m.fase {
                Fase::Grabando => {
                    m.fase = Fase::Pausada;
                    m.crono.parar();
                    m.reloj.stop();
                    r.reunion.pausar(sistema::momento());
                    m.ia.ordenar(Peticion::Pausar);
                }
                Fase::Pausada => {
                    m.fase = Fase::Grabando;
                    m.crono.seguir();
                    m.reloj.restart();
                    r.reunion.reanudar(sistema::momento());
                    m.ia.ordenar(Peticion::Reanudar);
                }
                _ => return,
            }
        }
        self.guardar_reunion();
        self.pintar_captura();
    }

    pub fn parar_captura(&self) {
        {
            let mut m = self.captura.marcha.borrow_mut();
            let Some(m) = m.as_mut() else { return };
            if m.fase == Fase::Terminando {
                return;
            }
            m.fase = Fase::Terminando;
            m.crono.parar();
            m.reloj.stop();
            m.fin = Some(sistema::momento());
            m.ia.ordenar(Peticion::Parar);
        }
        self.pintar_captura();
    }

    /// Escribe la reunión con lo que haya. Si no se puede, lo dice y se vuelve a intentar.
    fn guardar_reunion(&self) {
        let aviso = match &mut *self.captura.marcha.borrow_mut() {
            Some(Marcha { reunion: Some(r), fin, .. }) => {
                r.guardado = Instant::now();
                let texto = r.reunion.texto(fin.unwrap_or_else(sistema::momento));
                match r.archivo.guardar(&texto) {
                    Ok(None) => None,
                    Ok(Some(_)) => Some(format!("El archivo cambió: la reunión sigue en «{}»", r.archivo.nombre())),
                    Err(e) => Some(format!("{e:#}")),
                }
            }
            _ => None,
        };
        if let Some(a) = aviso {
            self.avisar_captura(a);
        }
    }

    /// Suelta la captura, y con ella su `calco-ia`, y deja la reunión escrita.
    fn soltar_captura(&self, fallo: Option<String>) -> Option<Final> {
        let m = self.captura.marcha.take()?;
        m.reloj.stop();
        let Some(mut r) = m.reunion else {
            let texto = junto(m.oido);
            let bien = fallo.is_none() && !texto.is_empty();
            let aviso = match (fallo, texto.is_empty()) {
                (Some(e), true) => e,
                (Some(_), false) => "La grabación se cortó. Lo que había está copiado".into(),
                (None, true) => "No se oyó ninguna voz".into(),
                (None, false) => "Copiado. Pégalo con Ctrl + V".into(),
            };
            return Some(Final { bien, texto, ruta: None, aviso });
        };
        let fin = r.reunion.parar(m.fin.unwrap_or_else(sistema::momento));
        let texto = r.reunion.texto(fin);
        let guardado = r.archivo.guardar(&texto).map(drop).or_else(|e| {
            // Lo dicho no se pierde porque un disco ya no esté.
            let mesa = sistema::escritorio().context("el Escritorio no está")?;
            let otro = Archivo::crear(ruta_libre(&mesa, Some(&r.archivo.nombre()), sistema::momento().fecha));
            r.archivo = otro.map_err(|_| e)?;
            r.archivo.guardar(&texto).map(drop)
        });
        let bien = fallo.is_none();
        let aviso = match (guardado, fallo) {
            // Ni ahí: que quede al menos en la lista.
            (Err(e), _) => {
                return Some(Final { bien: false, texto, ruta: None, aviso: format!("{e:#}. El texto está copiado") });
            }
            (_, Some(_)) => "La grabación se cortó. Lo que había está guardado".into(),
            _ => format!("Guardada: {}", r.archivo.nombre()),
        };
        Some(Final { bien, texto: String::new(), ruta: Some(r.archivo.ruta), aviso })
    }

    fn entregar_captura(&self, fallo: Option<String>) {
        let Some(f) = self.soltar_captura(fallo) else { return };
        self.pintar_captura();
        if f.texto.is_empty() {
            return self.contar_captura(f.aviso, f.bien, f.ruta);
        }
        Timer::single_shot(CORTESIA, move || {
            en_la_ventana(move |app| match app.copiar_captura(&f.texto) {
                Ok(()) => app.contar_captura(f.aviso, f.bien, None),
                Err(e) => app.contar_captura(format!("{e:#}"), false, None),
            });
        });
    }

    fn copiar_captura(&self, texto: &str) -> Result<()> {
        let hecho = portapapeles::copiar(texto, &mut self.historial.borrow_mut(), sistema::ahora());
        if self.visible.get() {
            self.refrescar();
        }
        hecho
    }

    /// Al salir de Calco o apagar Windows: para, espera un poco a que entienda lo último y guarda.
    pub(super) fn acabar_captura(&self, limite: Duration) {
        if self.fase() == Fase::Nada {
            return;
        }
        self.parar_captura();
        self.guardar_reunion();
        let hasta = Instant::now() + limite;
        let fallo = loop {
            let r = match &*self.captura.marcha.borrow() {
                Some(m) => m.dichos.recv_timeout(hasta.saturating_duration_since(Instant::now())),
                None => return,
            };
            match r {
                Ok(Respuesta::Fallo(e)) => break Some(e),
                Ok(r) if !r.es_final() => self.oir(r),
                _ => break None,
            }
        };
        if let Some(f) = self.soltar_captura(fallo)
            && !f.texto.is_empty()
        {
            let _ = self.copiar_captura(&f.texto);
        }
    }

    /// Algo que conviene saber mientras se graba. En el marcador no cabe: sale el indicador.
    fn avisar_captura(&self, t: String) {
        let marcador = self.captura.flotante.borrow().as_ref().is_some_and(|f| f.es_marcador());
        if marcador {
            self.mostrar_flotante(false);
        }
        if let Some(m) = &mut *self.captura.marcha.borrow_mut() {
            m.ultimo = t.clone();
        }
        self.contar(t);
        self.pintar_captura();
    }

    /// Cómo acabó. Se quita solo.
    fn contar_captura(&self, t: String, bien: bool, abrir: Option<PathBuf>) {
        // Leerlo cuesta más cuanto más largo es.
        let minimo = Duration::from_secs(if abrir.is_some() { 8 } else { 4 });
        let dura = minimo.max(Duration::from_millis(80 * t.chars().count() as u64));
        let con_abrir = abrir.is_some();
        self.captura.ultima.replace(abrir);
        let puesto = self.captura.flotante.borrow().clone().filter(|f| !f.es_marcador());
        let f = puesto.map_or_else(|| Flotante::indicador(&self.ajustes.borrow()), Ok);
        match f {
            Ok(f) => {
                f.avisar(&t, bien, con_abrir);
                self.captura.flotante.replace(Some(f));
                self.captura.fin.start(TimerMode::SingleShot, dura, || {
                    en_la_ventana(|app| drop(app.captura.flotante.take()));
                });
            }
            Err(_) => self.contar(t),
        }
    }

    fn pintar_captura(&self) {
        let c = self.ui.global::<ui::Captura>();
        let e = match &*self.captura.marcha.borrow() {
            Some(m) => m.estado(),
            None => return c.set_fase(Fase::Nada as i32),
        };
        c.set_fase(e.fase);
        c.set_reunion(e.reunion);
        c.set_tiempo((&e.tiempo).into());
        if let Some(f) = &*self.captura.flotante.borrow() {
            f.poner(&e);
        }
    }
}

impl Marcha {
    fn estado(&self) -> Estado {
        let reunion = self.ajustes.modo == Modo::Reunion;
        let nota = match (&self.reunion, self.fase) {
            (_, Fase::Pausada) => " en pausa".into(),
            (Some(r), _) => format!(" · guardado hace {} s", r.guardado.elapsed().as_secs()),
            (None, _) => format!(" de {}:00", self.ajustes.tope),
        };
        let frase = match self.fase {
            Fase::Pausada => "No se está grabando".into(),
            _ if self.ultimo.is_empty() => "Escuchando…".into(),
            // Con la pausa al lado queda menos sitio.
            _ => ultimas(&self.ultimo, if reunion { 34 } else { 42 }),
        };
        Estado { fase: self.fase as i32, reunion, tiempo: reloj(self.crono.van()), nota, frase }
    }
}

/// El final de una frase larga, sin partir palabras.
pub(crate) fn ultimas(t: &str, max: usize) -> String {
    let sobran = t.chars().count().saturating_sub(max);
    match t.char_indices().nth(sobran) {
        Some((i, _)) if sobran > 0 => format!("…{}", t[i..].split_once(' ').map_or(&t[i..], |x| x.1)),
        _ => t.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use calco_nucleo::captura::Quien;
    use tempfile::TempDir;

    use super::*;

    fn nombres(d: &TempDir) -> Vec<String> {
        let mut v: Vec<_> =
            fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn se_reescribe_sin_dejar_temporales() {
        let d = TempDir::new().unwrap();
        let r = d.path().join("Reunión ñ.md");
        let mut a = Archivo::crear(r.clone()).unwrap();
        for t in ["uno", "uno, dos"] {
            assert_eq!(a.guardar(t).unwrap(), None);
            assert_eq!(fs::read_to_string(&r).unwrap(), t);
        }
        assert_eq!(nombres(&d), ["Reunión ñ.md"]);
        assert!(Archivo::crear(r).is_err(), "no pisa uno que ya está");
    }

    #[test]
    fn si_alguien_lo_cambia_sigue_en_otro() {
        let d = TempDir::new().unwrap();
        let r = d.path().join("Ventas.md");
        let mut a = Archivo::crear(r.clone()).unwrap();
        a.guardar("uno").unwrap();
        fs::write(&r, "mis notas").unwrap();
        let dos = d.path().join("Ventas (2).md");
        assert_eq!(a.guardar("uno, dos").unwrap(), Some(dos.clone()));
        assert_eq!(a.guardar("uno, dos, tres").unwrap(), None);
        assert_eq!(fs::read_to_string(&r).unwrap(), "mis notas");
        assert_eq!(fs::read_to_string(&dos).unwrap(), "uno, dos, tres");
        // Si lo borran, vuelve.
        fs::remove_file(&dos).unwrap();
        assert_eq!(a.guardar("todo").unwrap(), None);
        assert_eq!(fs::read_to_string(&dos).unwrap(), "todo");
    }

    #[test]
    fn si_esta_ocupado_se_intenta_otra_vez() {
        let d = TempDir::new().unwrap();
        let r = d.path().join("a.md");
        let mut a = Archivo::crear(r.clone()).unwrap();
        a.guardar("uno").unwrap();
        const SOLO_LEER: u32 = 1;
        for compartir in [0, SOLO_LEER] {
            let f = fs::OpenOptions::new().read(true).share_mode(compartir).open(&r).unwrap();
            assert!(a.guardar("uno, dos").is_err());
            drop(f);
            assert_eq!(nombres(&d), ["a.md"]);
        }
        assert_eq!(a.guardar("uno, dos").unwrap(), None);
        assert_eq!(fs::read_to_string(&r).unwrap(), "uno, dos");
    }

    #[test]
    fn sin_su_carpeta_va_al_escritorio() {
        let (mia, mesa) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let escritorio = || Some(mesa.path().to_path_buf());
        let mut a = AjustesCaptura::default();
        assert_eq!(carpeta_de_reuniones(&a, escritorio()).unwrap(), (mesa.path().into(), None));
        a.carpeta = Some(mia.path().into());
        assert_eq!(carpeta_de_reuniones(&a, escritorio()).unwrap(), (mia.path().into(), None));
        a.carpeta = Some(mia.path().join("Actas"));
        let (c, aviso) = carpeta_de_reuniones(&a, escritorio()).unwrap();
        assert!(c == mesa.path() && aviso.unwrap().contains("«Actas»"));
        assert!(carpeta_de_reuniones(&a, None).is_err());
    }

    #[test]
    fn lo_oido_va_por_orden_y_el_tiempo_se_lee() {
        let f = |inicio_ms, t: &str| Frase { quien: Quien::Pc, inicio_ms, texto: t.into() };
        assert_eq!(junto(vec![f(9, " Dos. "), f(1, "Uno."), f(3, " ")]), "Uno. Dos.");
        assert_eq!(junto(vec![]), "");
        assert_eq!((ultimas("uno dos", 7), ultimas("uno dos tres", 7)), ("uno dos".into(), "…tres".into()));
        assert_eq!(ultimas(&"ñ".repeat(9), 4), "…ññññ");
        for (s, t) in [(0, "0:00"), (84, "1:24"), (3599, "59:59"), (3723, "1:02:03")] {
            assert_eq!(reloj(Duration::from_secs(s)), t);
        }
    }
}
