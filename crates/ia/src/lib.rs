//! El proceso de IA de Calco. Vive solo mientras se usa: al cerrarse devuelve toda la memoria.

mod audio;
mod descarga;
pub mod directo;
mod fondo;
pub mod grabar;
mod imagen;
mod sonido;
mod texto;
mod tiny;
mod traducir;
mod traer;
mod transcribir;
mod voz;

use std::{cell::RefCell, path::PathBuf, sync::mpsc::Receiver};

use anyhow::{Result, anyhow};
use calco_nucleo::{
    captura::Quien,
    ia::{Captura, Paquete, Peticion, Respuesta, Transcriptor},
};
use directo::{Orden, Oyente, PorTrozos, Seguir};
use grabar::Fuente;
use ort::session::Session;

/// Los motores ya cargados. Cada uno se carga la primera vez que se usa.
pub struct Taller {
    modelos: PathBuf,
    /// La carpeta del usuario, donde puede haber modelos ya descargados.
    usuario: Option<PathBuf>,
    ocria: Option<ocria::OcriaEngine>,
    tiny: Option<tiny::Tiny>,
    whistle: Option<transcribir::Whistle>,
    cohere: Option<transcribir::Cohere>,
    versor: Option<traducir::Versor>,
    supertonic: Option<voz::Supertonic>,
    recortador: Option<fondo::Recortador>,
}

type Avance<'a> = &'a mut dyn FnMut(f32);

impl Taller {
    pub fn nuevo(modelos: PathBuf, usuario: Option<PathBuf>) -> Taller {
        Taller {
            modelos,
            usuario,
            ocria: None,
            tiny: None,
            whistle: None,
            cohere: None,
            versor: None,
            supertonic: None,
            recortador: None,
        }
    }

    pub fn atender(&mut self, p: Peticion, adjunto: &[u8], avance: Avance) -> Respuesta {
        match self.hacer(p, adjunto, avance) {
            Ok(r) => r,
            Err(e) => Respuesta::Fallo(format!("{e:#}")),
        }
    }

    fn hacer(&mut self, p: Peticion, adjunto: &[u8], avance: Avance) -> Result<Respuesta> {
        if let Peticion::Bajar { paquetes } = &p {
            descarga::bajar(paquetes, &self.modelos, self.usuario.as_deref(), avance)?;
            return Ok(Respuesta::Hecho);
        }
        self.comprobar(&p)?;
        let texto = match p {
            Peticion::SacarTexto => {
                let (motor, dir) = (self.motor(), self.carpeta(Paquete::Ocria));
                let m = cargar(&mut self.ocria, || {
                    Ok(ocria::OcriaEngine::load(&dir, Some(&motor), ocria::OcriaOptions::default())?)
                })?;
                Some(imagen::leer(m, adjunto)?)
            }
            Peticion::Transcribir { ruta, con, idioma } => {
                let pcm = audio::leer(&ruta)?;
                Some(match con {
                    Transcriptor::Tiny => {
                        let idioma = idioma.ok_or_else(sin_idioma)?;
                        // El de otro paquete se suelta antes de cargar: no caben dos sin necesidad.
                        self.tiny.take_if(|t| !t.sirve(&idioma));
                        cargar(&mut self.tiny, || tiny::Tiny::abrir(&self.modelos, &idioma))?
                            .transcribir(&pcm, &idioma, avance)?
                    }
                    Transcriptor::Whistle => self.whistle()?.transcribir(&pcm, idioma.as_deref(), avance)?,
                    Transcriptor::Cohere => {
                        let idioma = idioma.map_or_else(|| self.whistle()?.idioma(&pcm), Ok)?;
                        self.runtime()?;
                        let dir = self.carpeta(Paquete::Cohere);
                        cargar(&mut self.cohere, || transcribir::Cohere::abrir(&dir))?
                            .transcribir(&pcm, &idioma, avance)?
                    }
                })
            }
            Peticion::Traducir { texto, de, a } => {
                self.runtime()?;
                let dir = self.carpeta(Paquete::Versor);
                let m = cargar(&mut self.versor, || traducir::Versor::abrir(&dir))?;
                let (texto, de, a) = m.traducir(&texto, de.as_deref(), a.as_deref(), avance)?;
                return Ok(Respuesta::Traducido { texto, de: de.into(), a: a.into() });
            }
            Peticion::Escuchar { texto, con: calco_nucleo::ia::Voz::Windows } => {
                voz::windows(&texto)?;
                None
            }
            Peticion::Escuchar { texto, con: calco_nucleo::ia::Voz::Supertonic } => {
                self.runtime()?;
                let dir = self.carpeta(Paquete::Supertonic);
                cargar(&mut self.supertonic, || voz::Supertonic::abrir(&dir))?.leer(&texto)?;
                None
            }
            Peticion::Reproducir { ruta, desde } => {
                sonido::reproducir(&ruta, desde, 1.0, avance)?;
                None
            }
            Peticion::Traer { url, carpeta } => {
                Some(traer::traer(&url, &carpeta, traer::TOPE, avance)?.to_string_lossy().into_owned())
            }
            Peticion::QuitarFondo { carpeta, nombre } => {
                self.runtime()?;
                let dir = self.carpeta(Paquete::Fondo);
                let r = cargar(&mut self.recortador, || fondo::Recortador::abrir(&dir))?;
                Some(r.quitar(adjunto, &carpeta, &nombre)?.to_string_lossy().into_owned())
            }
            // Las de la captura no pasan por aquí.
            Peticion::Bajar { .. }
            | Peticion::Capturar(_)
            | Peticion::Pausar
            | Peticion::Reanudar
            | Peticion::Parar => None,
        };
        Ok(texto.map_or(Respuesta::Hecho, Respuesta::Texto))
    }

    fn comprobar(&self, p: &Peticion) -> Result<()> {
        match p.paquetes().iter().find(|q| !q.faltan(&self.modelos).is_empty()) {
            Some(falta) => Err(anyhow!("falta descargar {}", falta.nombre())),
            None => Ok(()),
        }
    }

    /// Graba y transcribe hasta que se le diga. Mientras, atiende `ordenes`.
    pub fn capturar(&self, c: Captura, ordenes: &Receiver<Orden>, decir: &mut dyn FnMut(Respuesta)) -> Respuesta {
        match self.grabar(c, ordenes, decir) {
            Ok(()) => Respuesta::Hecho,
            Err(e) => Respuesta::Fallo(format!("{e:#}")),
        }
    }

    fn grabar(&self, c: Captura, ordenes: &Receiver<Orden>, decir: &mut dyn FnMut(Respuesta)) -> Result<()> {
        self.comprobar(&Peticion::Capturar(c.clone()))?;
        if c.con == Transcriptor::Cohere {
            self.runtime()?;
        }
        let (fuentes, aviso) =
            directo::fuentes(c.escucha, |q| Ok(Box::new(grabar::Pista::abrir(q)?) as Box<dyn Fuente>))?;
        decir(Respuesta::Grabando);
        if let Some(a) = aviso {
            decir(Respuesta::Aviso(a));
        }
        let quienes: Vec<_> = fuentes.iter().map(|f| f.quien()).collect();
        directo::capturar(c.tope_s, fuentes, |seguir| self.oyentes(&c, &quienes, seguir), ordenes, decir)
    }

    /// Carga el modelo que toca y da un oyente por cada fuente. No se queda cargado.
    fn oyentes(&self, c: &Captura, quienes: &[Quien], seguir: Seguir) -> Result<()> {
        let whistle = || transcribir::Whistle::abrir(&self.carpeta(Paquete::Whistle));
        match c.con {
            Transcriptor::Tiny => {
                let idioma = c.idioma.as_deref().ok_or_else(sin_idioma)?;
                let t = tiny::Tiny::abrir(&self.modelos, idioma)?.sin_parrafos()?;
                seguir(quienes.iter().map(|q| Box::new(t.en_directo(idioma, *q)) as Box<dyn Oyente>).collect());
            }
            Transcriptor::Whistle => {
                let w = whistle()?;
                let uno = |q: &Quien| PorTrozos::nuevo(*q, |x| w.trozo(x, c.idioma.as_deref()));
                seguir(quienes.iter().map(|q| Box::new(uno(q)) as Box<dyn Oyente>).collect());
            }
            Transcriptor::Cohere => {
                let modelo = RefCell::new(transcribir::Cohere::abrir(&self.carpeta(Paquete::Cohere))?);
                // El idioma se reconoce con lo primero que se oiga, y ya no cambia.
                let idioma = RefCell::new(c.idioma.clone());
                let w = if c.idioma.is_none() { Some(whistle()?) } else { None };
                let leer = |x: &[f32]| {
                    let falta = idioma.borrow().is_none();
                    if let (true, Some(w)) = (falta, &w) {
                        let Ok(i) = w.idioma(x) else { return Ok(String::new()) };
                        idioma.replace(Some(i));
                    }
                    let i = idioma.borrow().clone().unwrap_or_default();
                    modelo.borrow_mut().trozo(x, &i)
                };
                seguir(quienes.iter().map(|q| Box::new(PorTrozos::nuevo(*q, leer)) as Box<dyn Oyente>).collect());
            }
        }
        Ok(())
    }

    fn whistle(&mut self) -> Result<&mut transcribir::Whistle> {
        let dir = self.carpeta(Paquete::Whistle);
        cargar(&mut self.whistle, || transcribir::Whistle::abrir(&dir))
    }

    fn carpeta(&self, p: Paquete) -> PathBuf {
        p.carpeta(&self.modelos)
    }

    fn motor(&self) -> PathBuf {
        self.carpeta(Paquete::Motor).join("onnxruntime.dll")
    }

    fn runtime(&self) -> Result<()> {
        Ok(ocria::init_runtime(Some(&self.motor()), 0)?)
    }
}

fn sin_idioma() -> anyhow::Error {
    anyhow!("TinyASR necesita saber el idioma")
}

fn cargar<T>(sitio: &mut Option<T>, abrir: impl FnOnce() -> Result<T>) -> Result<&mut T> {
    if sitio.is_none() {
        *sitio = Some(abrir()?);
    }
    Ok(sitio.as_mut().expect("recién puesto"))
}

/// Un modelo ONNX en el procesador, con los hilos que comparten todos.
fn sesion(ruta: &std::path::Path) -> Result<Session> {
    let env = ocria::environment().ok_or_else(|| anyhow!("ONNX Runtime no está cargado"))?;
    let mal = |e: ort::Error| anyhow!("{}: {e}", ruta.display());
    let cpu = ort::ep::CPU::default().with_arena_allocator(false).build();
    Session::builder(env)
        .map_err(mal)?
        .with_auto_device(ort::session::builder::AutoDevicePolicy::PreferCPU)
        .map_err(|e| mal(e.into()))?
        .with_execution_providers([cpu])
        .map_err(|e| mal(e.into()))?
        .commit_from_file(ruta)
        .map_err(mal)
}
