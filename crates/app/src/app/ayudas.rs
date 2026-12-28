//! Lo que Calco hace con lo copiado: sacar texto, transcribir, traducir, leer y convertir.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use calco_nucleo::{
    Ajustes, Elemento, MAX_TEXTO, Medio, Nuevo, Reposo, Salida, Tipo, en_la_web,
    ia::{Captura, Paquete, Peticion, Respuesta},
    idiomas::{VERSOR, destino},
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, Win32WindowHandle, WindowHandle,
};
use slint::ComponentHandle;

use super::{App, carpetas::suelto, en_la_ventana, recibir};
use crate::{
    conversor::{self, Conversion, Entrada},
    ia::Ia,
    portapapeles, sistema,
    ui::{Acciones, Ayuda, Menus, Opciones},
    ventana::{self, opciones},
};

/// La ventana de Calco, para que otra se abra delante de ella desde otro hilo.
struct Duena(isize);

impl HasWindowHandle for Duena {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let h = std::num::NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        // La ventana de Calco existe mientras Calco está en marcha.
        Ok(unsafe { WindowHandle::borrow_raw(Win32WindowHandle::new(h).into()) })
    }
}

impl HasDisplayHandle for Duena {
    fn display_handle(&self) -> std::result::Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

const NADA: i32 = 0;
const TRABAJANDO: i32 = 1;
const RESULTADO: i32 = 2;
const DESCARGA: i32 = 3;
const FORMATOS: i32 = 4;
const FALLO: i32 = 5;

/// En la hoja de convertir va junto a los formatos, pero lo hace la IA.
const SIN_FONDO: &str = "sin fondo";

/// Lo que se enseña de un resultado muy largo; al copiarlo o guardarlo va entero.
const A_LA_VISTA: usize = 20_000;

/// Algo que se le ha pedido a la IA para un elemento.
#[derive(Clone)]
struct Trabajo {
    elemento: i64,
    /// Con qué nombre se guarda el resultado. Vacío: no se guarda.
    clave: String,
    titulo: &'static str,
    /// Lo que se dice mientras tanto.
    haciendo: &'static str,
    peticion: Peticion,
    adjunto: Vec<u8>,
}

/// Una traducción, de qué idioma y a cuál.
#[derive(Debug, PartialEq)]
struct Traduccion {
    texto: String,
    de: String,
    a: String,
}

impl Traduccion {
    /// Como se guarda junto al elemento: los idiomas en el primer renglón.
    fn guardada(&self) -> String {
        format!("{} {}\n{}", self.de, self.a, self.texto)
    }

    fn leer(t: &str) -> Option<Traduccion> {
        let (idiomas, texto) = t.split_once('\n')?;
        let (de, a) = idiomas.split_once(' ')?;
        let vale = |c| VERSOR.iter().any(|i| i.codigo == c);
        (vale(de) && vale(a)).then(|| Traduccion { texto: texto.into(), de: de.into(), a: a.into() })
    }
}

#[derive(Default)]
enum Estado {
    #[default]
    Nada,
    /// Esperando permiso para descargar lo que falta.
    PorBajar(Trabajo),
    Bajando(Trabajo),
    Pensando(Trabajo),
    EligeFormato(Elemento),
    Convirtiendo {
        de: Elemento,
        _en_marcha: Conversion,
    },
    Listo(Elemento),
    Fallo(Trabajo),
    FalloAlConvertir(Elemento),
}

pub(super) struct Ayudas {
    ia: Ia,
    modelos: PathBuf,
    convertidos: PathBuf,
    /// Se vuelve a buscar al abrir la ventana: puede instalarse con Calco en marcha.
    filee: RefCell<Option<PathBuf>>,
    /// El número de lo último que se pidió. Lo que llegue con otro ya no interesa.
    turno: Cell<u64>,
    reposo: Cell<Reposo>,
    estado: RefCell<Estado>,
    /// La traducción que se ve, o la que se está haciendo.
    traduccion: RefCell<Option<Trabajo>>,
}

impl Ayudas {
    pub(super) fn nuevas(modelos: PathBuf, convertidos: PathBuf, reposo: Reposo) -> Result<Ayudas> {
        let ia = Ia::nueva(programa(&modelos)?, espera(reposo), |n, r| en_la_ventana(move |app| app.respondio(n, r)))?;
        Ok(Ayudas {
            ia,
            modelos,
            convertidos,
            filee: RefCell::default(),
            turno: Cell::default(),
            reposo: Cell::new(reposo),
            estado: RefCell::default(),
            traduccion: RefCell::default(),
        })
    }

    pub(super) fn modelos(&self) -> &Path {
        &self.modelos
    }

    pub(super) fn reposar(&self, r: Reposo) {
        if self.reposo.replace(r) != r {
            self.ia.reposo(espera(r));
        }
    }

    pub(super) fn cancelar(&self) {
        // La IA solo se cierra si estaba a medias: si no, sigue lista para lo próximo.
        if matches!(*self.estado.borrow(), Estado::Pensando(_) | Estado::Bajando(_)) {
            self.ia.cancelar(self.turno.get());
        }
        self.turno.set(self.turno.get() + 1);
        self.estado.take();
    }

    /// Responde a lo último que se pidió.
    fn vale(&self, n: u64) -> bool {
        n == self.turno.get()
    }

    fn nuevo_turno(&self) -> u64 {
        self.turno.set(self.turno.get() + 1);
        self.turno.get()
    }
}

/// Cómo se abre `calco-ia`, que va junto a Calco.
pub(super) fn programa(modelos: &Path) -> Result<impl Fn() -> std::process::Command + Send + 'static> {
    let programa = std::env::current_exe()?.with_file_name("calco-ia.exe");
    let modelos = modelos.to_owned();
    Ok(move || {
        let mut c = sistema::programa(&programa);
        c.arg(&modelos);
        c
    })
}

fn espera(r: Reposo) -> Duration {
    Duration::from_secs(60 * u64::from(r.minutos()))
}

/// Sin `de`, se detecta. `a` es el idioma que se prefiere.
fn traducir(elemento: i64, texto: String, de: Option<&str>, a: Option<&str>) -> Trabajo {
    Trabajo {
        elemento,
        clave: format!("traducir {} {}", de.unwrap_or("auto"), a.unwrap_or("auto")),
        titulo: "Traducción",
        haciendo: "Traduciendo",
        peticion: Peticion::Traducir { texto, de: de.map(Into::into), a: a.map(Into::into) },
        adjunto: Vec::new(),
    }
}

/// Prepara el trabajo que corresponde a un botón.
fn trabajo(que: &str, e: &Elemento, a: &Ajustes, salida: &Path) -> Result<Trabajo> {
    let texto = || e.texto.clone();
    let (clave, titulo, haciendo, peticion) = match que {
        "texto" => {
            let clave = e.rutas.first().map_or("texto".into(), |r| format!("texto {}", cambio(r)));
            (clave, "Texto de la imagen", "Sacando el texto", Peticion::SacarTexto)
        }
        "traer" => {
            let p = Peticion::Traer { url: texto(), carpeta: salida.into() };
            let que =
                if en_la_web(&e.texto) == Some(Medio::Audio) { "Trayendo el audio" } else { "Trayendo la imagen" };
            (String::new(), "Traer", que, p)
        }
        "fondo" => {
            let nombre = match e.rutas.first().and_then(|r| r.file_stem()) {
                Some(n) => format!("{} sin fondo", n.to_string_lossy()),
                None => format!("Imagen {} sin fondo", sistema::fecha()),
            };
            let p = Peticion::QuitarFondo { carpeta: salida.into(), nombre };
            (String::new(), "Sin fondo", "Quitando el fondo", p)
        }
        "traducir" => return Ok(traducir(e.id, texto(), None, a.traducir_a.as_deref())),
        "escuchar" => {
            let p = Peticion::Escuchar { texto: texto(), con: a.voz };
            (String::new(), "Escuchar", "Leyendo en voz alta", p)
        }
        "transcribir" => {
            let ruta = e.rutas.first().context("el audio ya no está")?.clone();
            let clave = {
                let idioma = a.idioma.as_deref().unwrap_or("auto");
                format!("transcribir {:?} {idioma} {}", a.transcriptor, cambio(&ruta))
            };
            (
                clave,
                "Transcripción",
                "Transcribiendo",
                Peticion::Transcribir { ruta, con: a.transcriptor, idioma: a.idioma.clone() },
            )
        }
        _ => anyhow::bail!("Calco no sabe hacer eso"),
    };
    let adjunto = match (&peticion, e.imagen.as_ref().or(e.rutas.first())) {
        (Peticion::SacarTexto | Peticion::QuitarFondo { .. }, Some(r)) => {
            std::fs::read(r).context("la imagen ya no está")?
        }
        _ => Vec::new(),
    };
    Ok(Trabajo { elemento: e.id, clave, titulo, haciendo, peticion, adjunto })
}

/// La carpeta elegida; si ya no está, la de Calco, y si esa no se puede usar, el Escritorio.
fn donde_guardar(s: &Salida, calco: &Path, escritorio: Option<PathBuf>) -> Result<PathBuf> {
    match (s, &escritorio) {
        (Salida::Carpeta(c), _) if c.is_dir() => return Ok(c.clone()),
        (Salida::Escritorio, Some(e)) if e.is_dir() => return Ok(e.clone()),
        _ => {}
    }
    if std::fs::create_dir_all(calco).is_ok() {
        return Ok(calco.into());
    }
    escritorio.filter(|e| e.is_dir()).context("No hay dónde guardar: ni la carpeta de Calco ni el Escritorio están")
}

/// Cuándo cambió un archivo por última vez. Si cambia, lo que se sacó de él ya no vale.
fn cambio(r: &Path) -> u128 {
    let t = r.metadata().and_then(|m| m.modified()).ok();
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis())
}

/// Lo que se va a convertir y su extensión.
fn entrada(e: &Elemento, fecha: &str) -> Result<(Entrada, String)> {
    Ok(match (e.tipo, e.rutas.first()) {
        (Tipo::Imagen, _) => {
            let r = e.imagen.as_ref().context("la imagen ya no está")?;
            let datos = std::fs::read(r).context("la imagen ya no está")?;
            (Entrada::Datos(format!("Imagen {fecha}.png"), datos), "png".into())
        }
        (Tipo::Html, _) => {
            let h = e.html.as_deref().context("ese elemento ya no tiene formato")?;
            (Entrada::Datos(format!("Copiado {fecha}.html"), conversor::pagina(h)), "html".into())
        }
        (_, Some(r)) => (Entrada::Archivo(r.clone()), extension(r)),
        _ => anyhow::bail!("Calco no sabe convertir eso"),
    })
}

fn extension(r: &Path) -> String {
    r.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// Lo que se deja en el portapapeles: MD y TXT como texto; lo demás, como archivos.
fn convertido(rutas: Vec<PathBuf>, a: &str) -> Elemento {
    if let ([r], "md" | "txt") = (&rutas[..], a)
        && r.metadata().is_ok_and(|m| m.len() <= MAX_TEXTO as u64)
        && let Ok(b) = std::fs::read(r)
    {
        let t = String::from_utf8_lossy(&b);
        return suelto(t.trim_start_matches('\u{feff}').trim_end().into());
    }
    Elemento { tipo: Tipo::Archivo, rutas, ..suelto(String::new()) }
}

fn megas(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_000_000))
}

/// Cuánto falta descargar y de qué, sin contar lo que ya tenga otro programa del equipo.
fn por_bajar(p: &Peticion, modelos: &Path, usuario: Option<&Path>) -> (Vec<Paquete>, u64, Vec<&'static str>) {
    let (mut faltan, mut bytes, mut nombres) = (Vec::new(), 0, Vec::new());
    for p in p.paquetes() {
        let archivos = p.faltan(modelos);
        if archivos.is_empty() {
            continue;
        }
        faltan.push(p);
        let suyo = |a: &&&_| usuario.is_none_or(|u| calco_nucleo::ia::Archivo::en_este_equipo(a, u).is_none());
        let n: u64 = archivos.iter().filter(suyo).map(|a| a.descarga()).sum();
        if n > 0 {
            bytes += n;
            if !nombres.contains(&p.nombre()) {
                nombres.push(p.nombre());
            }
        }
    }
    (faltan, bytes, nombres)
}

impl App {
    fn hoja(&self) -> Ayuda<'_> {
        self.ui.global::<Ayuda>()
    }

    pub(super) fn conectar_ayudas(self: &Rc<Self>) {
        macro_rules! con {
            (|$app:ident $(, $p:ident)*| $e:expr) => {{
                let $app = self.clone();
                move |$($p),*| $e
            }};
        }
        self.ui.global::<Acciones>().on_hacer(con!(|app, id, que| app.hacer(id.into(), &que)));
        let h = self.hoja();
        h.on_aceptar(con!(|app| app.aceptar_ayuda()));
        h.on_cancelar(con!(|app| app.quitar_ayuda()));
        h.on_copiar(con!(|app| app.copiar_resultado()));
        h.on_guardar(con!(|app| app.guardar_resultado()));
        h.on_abrir_carpeta(con!(|app| app.abrir_carpeta()));
        h.on_convertir(con!(|app, a| app.convertir(&a)));
        h.on_mas(con!(|app| app.mas_formatos()));
        h.on_idiomas(con!(|app, cual| app.idiomas_al_traducir(&cual)));
        h.on_elegir_idioma(con!(|app, cual, c| app.elegir_idioma(&cual, &c)));
        let app = self.clone();
        self.ui.global::<Opciones>().on_elegir_carpeta(move || app.elegir_carpeta());
        self.buscar_filee();
    }

    /// Pregunta dónde guardar lo convertido.
    fn elegir_carpeta(&self) {
        self.elegir_carpeta_para("salida", "Dónde guardar lo convertido", self.salida().ok());
    }

    /// Pregunta por una carpeta para un ajuste, sin parar la ventana.
    pub(super) fn elegir_carpeta_para(&self, clave: &'static str, titulo: &'static str, ahora: Option<PathBuf>) {
        let Some(h) = ventana::hwnd(self.ui.window()) else { return };
        let duena = Duena(h as isize);
        let ahora = ahora.filter(|r| r.is_dir());
        // Al ir a la otra ventana, esta no debe cerrarse.
        self.con_foco.set(false);
        thread::spawn(move || {
            let mut d = rfd::FileDialog::new().set_title(titulo).set_parent(&duena);
            if let Some(r) = ahora {
                d = d.set_directory(r);
            }
            let elegida = d.pick_folder();
            en_la_ventana(move |app| {
                if let Some(r) = elegida {
                    app.cambiar(clave, &r.to_string_lossy());
                }
            });
        });
    }

    /// Dónde se guarda ahora. Si la carpeta elegida ya no está, se vuelve a elegir Calco.
    fn salida(&self) -> Result<PathBuf> {
        let elegida = self.ajustes.borrow().salida.clone();
        if let Salida::Carpeta(c) = &elegida
            && !c.is_dir()
        {
            self.cambiar("salida", "calco");
            let nombre = c.file_name().unwrap_or(c.as_os_str()).to_string_lossy();
            self.contar(format!("La carpeta «{nombre}» ya no está: ahora se guarda en Calco"));
        }
        donde_guardar(&elegida, &self.ayudas.convertidos, sistema::escritorio())
    }

    pub(super) fn buscar_filee(&self) {
        if self.ayudas.filee.borrow().is_some() {
            return;
        }
        let encontrado = conversor::buscar();
        self.ui.global::<Opciones>().set_filee(encontrado.is_some());
        self.ayudas.filee.replace(encontrado.clone());
        // Preguntarle a Filee tarda: sus botones aparecen en cuanto responde.
        if let Some(filee) = encontrado {
            thread::spawn(move || {
                let r = conversor::extensiones(&filee);
                en_la_ventana(move |app| app.sabe_convertir(r));
            });
        }
    }

    fn sabe_convertir(&self, r: Result<HashSet<String>>) {
        match r {
            Ok(c) => {
                self.vista.poner_convertibles(c);
                if self.visible.get() {
                    self.refrescar();
                }
            }
            Err(e) => self.contar(format!("No se puede convertir: {e:#}")),
        }
    }

    fn hacer(&self, id: i64, que: &str) {
        let hecho = (|| -> Result<()> {
            let e = self.historial.borrow().elemento(id)?.context("ese elemento ya no está")?;
            if que == "convertir" {
                self.elegir_formato(e);
                return Ok(());
            }
            let salida = match que {
                "fondo" => self.salida()?,
                "traer" => donde_guardar(&Salida::Calco, &self.ayudas.convertidos, sistema::escritorio())?,
                _ => PathBuf::new(),
            };
            let t = trabajo(que, &e, &self.ajustes.borrow(), &salida)?;
            self.ensenar_o_empezar(t)
        })();
        if let Err(e) = hecho {
            self.contar(format!("{e:#}"));
        }
    }

    fn idiomas_al_traducir(&self, cual: &str) -> slint::ModelRc<crate::ui::Opcion> {
        ventana::idiomas_al_traducir((cual == "a").then(|| self.hoja().get_origen()).as_deref())
    }

    /// Traduce otra vez, sin salir de la hoja. El destino se recuerda; el origen, no.
    fn elegir_idioma(&self, cual: &str, codigo: &str) {
        let (h, t) = (self.hoja(), self.ayudas.traduccion.borrow().clone());
        let Some(Trabajo { elemento, peticion: Peticion::Traducir { texto, de, .. }, .. }) = t else { return };
        let puesto = if cual == "a" { h.get_a() } else { h.get_de() };
        if cual == "a" {
            self.cambiar("traducir_a", codigo);
        }
        if puesto == codigo {
            return;
        }
        let de = if cual == "a" { de } else { Some(codigo.to_owned()).filter(|c| c != "auto") };
        let a = self.ajustes.borrow().traducir_a.clone();
        // Lo que estuviera a medias ya no interesa.
        self.ayudas.cancelar();
        if let Err(e) = self.ensenar_o_empezar(traducir(elemento, texto, de.as_deref(), a.as_deref())) {
            self.poner_hoja_de_fallo(&format!("{e:#}"), Estado::Nada);
        }
    }

    /// Lo que dicen los dos selectores. `origen` y `a` son `None` mientras no se sepan.
    fn poner_idiomas(&self, t: &Trabajo, origen: Option<&str>, a: Option<&str>) {
        let Peticion::Traducir { texto, de, .. } = &t.peticion else { return };
        let nombre = |c: &str| VERSOR.iter().find(|i| i.codigo == c).map_or("", |i| i.nombre);
        let h = self.hoja();
        h.set_original(
            texto.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect::<String>().into(),
        );
        h.set_de(de.as_deref().unwrap_or("auto").into());
        h.set_de_nombre(match (de, origen) {
            (Some(d), _) => nombre(d).into(),
            (None, Some(o)) => format!("{} (auto)", nombre(o)).into(),
            (None, None) => "Detectar idioma".into(),
        });
        if let Some(o) = origen {
            h.set_origen(o.into());
        }
        if let Some(a) = a {
            h.set_a(a.into());
            h.set_a_nombre(nombre(a).into());
        }
    }

    fn ensenar_traduccion(&self, t: &Trabajo, x: Traduccion) {
        self.ensenar(t.titulo, suelto(x.texto), "");
        self.poner_idiomas(t, Some(&x.de), Some(&x.a));
        self.hoja().set_traduccion(true);
    }

    /// Si ya se hizo antes, se enseña lo guardado.
    fn ensenar_o_empezar(&self, t: Trabajo) -> Result<()> {
        let ya = self.historial.borrow().resultado(t.elemento, &t.clave)?;
        match (&t.peticion, ya) {
            (Peticion::Traducir { .. }, ya) => {
                self.ayudas.traduccion.replace(Some(t.clone()));
                match ya.as_deref().and_then(Traduccion::leer) {
                    Some(ya) => self.ensenar_traduccion(&t, ya),
                    None => self.empezar(t),
                }
            }
            (_, Some(ya)) => self.ensenar(t.titulo, suelto(ya), ""),
            _ => self.empezar(t),
        }
        Ok(())
    }

    /// Lo hace o, si falta algún modelo, pide permiso para descargarlo.
    fn empezar(&self, t: Trabajo) {
        let casa = std::env::home_dir();
        let (faltan, bytes, nombres) = por_bajar(&t.peticion, &self.ayudas.modelos, casa.as_deref());
        if faltan.is_empty() {
            return self.pensar(t);
        }
        if bytes == 0 {
            return self.bajar(t);
        }
        self.poner_hoja(
            DESCARGA,
            &format!("Descargar {}", megas(bytes)),
            &format!("Hace falta {}. Solo se descarga esta vez; después funciona sin internet.", nombres.join(" y ")),
        );
        self.ayudas.estado.replace(Estado::PorBajar(t));
    }

    fn bajar(&self, t: Trabajo) {
        let casa = std::env::home_dir();
        let (paquetes, bytes, _) = por_bajar(&t.peticion, &self.ayudas.modelos, casa.as_deref());
        let detalle = if bytes == 0 { "Ya estaba en tu equipo: solo se copia.".into() } else { megas(bytes) };
        self.poner_hoja(TRABAJANDO, if bytes == 0 { "Preparando el modelo" } else { "Descargando" }, &detalle);
        self.ayudas.ia.pedir(self.ayudas.nuevo_turno(), Peticion::Bajar { paquetes }, Vec::new());
        self.ayudas.estado.replace(Estado::Bajando(t));
    }

    /// La captura no se hace aquí, pero sus modelos se descargan como los demás.
    pub(super) fn preparar_captura(&self, c: Captura) {
        self.empezar(Trabajo {
            elemento: 0,
            clave: String::new(),
            titulo: "Capturar audio",
            haciendo: "Preparando",
            peticion: Peticion::Capturar(c),
            adjunto: Vec::new(),
        });
    }

    fn pensar(&self, t: Trabajo) {
        if let Peticion::Capturar(c) = t.peticion {
            self.quitar_ayuda();
            return self.grabar(c);
        }
        let detalle = if self.ayudas.ia.cargada() || t.peticion.paquetes().is_empty() {
            ""
        } else {
            "La primera vez tarda un poco más."
        };
        let h = self.hoja();
        if let (RESULTADO, true, Peticion::Traducir { de, a, .. }) = (h.get_estado(), h.get_traduccion(), &t.peticion) {
            // Lo anterior sigue a la vista, atenuado, con los idiomas nuevos ya puestos.
            h.set_avance(-1.0);
            h.set_rehaciendo(true);
            let detectado = (h.get_de() == "auto").then(|| h.get_origen());
            let origen = de.as_deref().or(detectado.as_deref());
            self.poner_idiomas(&t, origen, origen.map(|o| destino(o, a.as_deref())).or(a.as_deref()));
        } else {
            self.poner_hoja(TRABAJANDO, t.haciendo, detalle);
        }
        self.ayudas.ia.pedir(self.ayudas.nuevo_turno(), t.peticion.clone(), t.adjunto.clone());
        self.ayudas.estado.replace(Estado::Pensando(t));
    }

    fn respondio(&self, n: u64, r: Respuesta) {
        if !self.ayudas.vale(n) {
            return;
        }
        if let Respuesta::Avance(x) = r {
            return self.hoja().set_avance(x);
        }
        match (self.ayudas.estado.take(), r) {
            (Estado::Bajando(t), Respuesta::Hecho) => self.pensar(t),
            (Estado::Pensando(t), Respuesta::Texto(x)) if matches!(t.peticion, Peticion::Traer { .. }) => {
                self.quitar_ayuda();
                recibir(Ok(Nuevo::Archivos(vec![x.into()])), true);
            }
            (Estado::Pensando(t), Respuesta::Texto(x)) if matches!(t.peticion, Peticion::QuitarFondo { .. }) => {
                self.entregar(t.titulo, vec![x.into()], "png");
            }
            (Estado::Pensando(t), Respuesta::Texto(x)) => {
                if x.trim().is_empty() {
                    return self.poner_hoja_de_fallo("No se encontró ningún texto.", Estado::Fallo(t));
                }
                let guardado = self.historial.borrow_mut().guardar_resultado(t.elemento, &t.clave, &x);
                self.ensenar(t.titulo, suelto(x), "");
                if let Err(e) = guardado {
                    self.contar(format!("{e:#}"));
                }
            }
            (Estado::Pensando(t), Respuesta::Traducido { texto, de, a }) => {
                let x = Traduccion { texto, de, a };
                let guardado = self.historial.borrow_mut().guardar_resultado(t.elemento, &t.clave, &x.guardada());
                self.ensenar_traduccion(&t, x);
                if let Err(e) = guardado {
                    self.contar(format!("{e:#}"));
                }
            }
            (Estado::Pensando(_), Respuesta::Hecho) => self.quitar_ayuda(),
            (Estado::Pensando(t) | Estado::Bajando(t), Respuesta::Fallo(e)) => {
                self.poner_hoja_de_fallo(&e, Estado::Fallo(t));
            }
            (otro, _) => drop(self.ayudas.estado.replace(otro)),
        }
    }

    fn elegir_formato(&self, e: Elemento) {
        // Que se vea dónde se va a guardar de verdad.
        let _ = self.salida();
        let que = match &e.rutas[..] {
            [r, ..] => r.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            _ => String::new(),
        };
        self.poner_hoja(FORMATOS, "Convertir a…", &que);
        let es_imagen = e.miniatura.is_some();
        self.hoja().set_con_fondo(es_imagen);
        let ya = e.rutas.first().map(|r| extension(r)).unwrap_or_default();
        let primeros: Vec<_> = conversor::principales(if es_imagen { Tipo::Imagen } else { e.tipo })
            .iter()
            .filter(|f| **f != ya)
            .map(|f| f.to_string())
            .collect();
        let vacio = primeros.is_empty();
        self.poner_formatos(primeros);
        self.hoja().set_hay_mas(true);
        self.ayudas.estado.replace(Estado::EligeFormato(e));
        if vacio {
            self.mas_formatos();
        }
    }

    fn poner_formatos(&self, f: Vec<String>) {
        self.hoja().set_formatos(opciones(f.into_iter().map(|f| (f.clone(), f.to_uppercase()))));
    }

    fn mas_formatos(&self) {
        let ext = match &*self.ayudas.estado.borrow() {
            Estado::EligeFormato(e) => match (e.tipo, e.rutas.first()) {
                (Tipo::Imagen, _) => "png".into(),
                (Tipo::Html, _) => "html".into(),
                (_, Some(r)) => extension(r),
                _ => return,
            },
            _ => return,
        };
        let Some(filee) = self.ayudas.filee.borrow().clone() else { return };
        self.hoja().set_hay_mas(false);
        let n = self.ayudas.nuevo_turno();
        thread::spawn(move || {
            let r = conversor::destinos(&filee, &ext);
            en_la_ventana(move |app| {
                if app.ayudas.turno.get() == n {
                    match r {
                        Ok(f) => app.poner_formatos(f),
                        Err(e) => app.contar(format!("{e:#}")),
                    }
                }
            });
        });
    }

    fn convertir(&self, a: &str) {
        let Estado::EligeFormato(e) = self.ayudas.estado.take() else { return };
        if a == SIN_FONDO {
            return self.hacer(e.id, "fondo");
        }
        let Some(filee) = self.ayudas.filee.borrow().clone() else { return };
        let n = self.ayudas.nuevo_turno();
        let formato = a.to_owned();
        let avisar = move |r| en_la_ventana(move |app| app.convirtio(n, r, &formato));
        let empezada = entrada(&e, &sistema::fecha())
            .and_then(|(en, _)| Conversion::empezar(filee, en, a.into(), self.salida()?, avisar));
        match empezada {
            Ok(c) => {
                self.poner_hoja(TRABAJANDO, &format!("Convirtiendo a {}", a.to_uppercase()), "");
                self.ayudas.estado.replace(Estado::Convirtiendo { de: e, _en_marcha: c });
            }
            Err(x) => self.poner_hoja_de_fallo(&format!("{x:#}"), Estado::FalloAlConvertir(e)),
        }
    }

    fn convirtio(&self, n: u64, r: Result<Vec<PathBuf>>, a: &str) {
        if n != self.ayudas.turno.get() {
            return;
        }
        let Estado::Convirtiendo { de, .. } = self.ayudas.estado.take() else { return };
        match r {
            Ok(rutas) => self.entregar("Convertido", rutas, a),
            Err(e) => self.poner_hoja_de_fallo(&format!("{e:#}"), Estado::FalloAlConvertir(de)),
        }
    }

    /// Enseña unos archivos recién hechos, los deja copiados y, si toca, en la lista.
    fn entregar(&self, titulo: &str, rutas: Vec<PathBuf>, a: &str) {
        let carpeta = rutas.first().and_then(|r| r.parent()).map(Path::to_owned).unwrap_or_default();
        let e = convertido(rutas, a);
        // Con la ventana cerrada, puede haber algo más nuevo en el portapapeles.
        let copiado = self.visible.get() && portapapeles::escribir(&e).is_ok();
        let en_la_lista = self.ajustes.borrow().salida == Salida::Calco;
        let donde = if carpeta == self.ayudas.convertidos {
            "en la carpeta Calco de Descargas".into()
        } else if Some(&carpeta) == sistema::escritorio().as_ref() {
            "en el Escritorio".into()
        } else {
            format!("en {}", carpeta.display())
        };
        let donde = format!("Está {}{donde}.", if en_la_lista { "en tu lista y " } else { "" });
        if en_la_lista {
            let n = if e.rutas.is_empty() { Nuevo::Texto(e.texto.clone()) } else { Nuevo::Archivos(e.rutas.clone()) };
            recibir(Ok(n), true);
        }
        self.ensenar(titulo, e, &if copiado { format!("Ya está copiado. {donde}") } else { donde });
    }

    fn ensenar(&self, titulo: &str, e: Elemento, detalle: &str) {
        self.poner_hoja(RESULTADO, titulo, detalle);
        let h = self.hoja();
        h.set_archivo(!e.rutas.is_empty());
        let nombre = |r: &PathBuf| r.file_name().unwrap_or_default().to_string_lossy().into_owned();
        h.set_texto(match e.rutas.len() {
            0 => match e.texto.char_indices().nth(A_LA_VISTA) {
                Some((i, _)) => {
                    format!("{}…\n\n(Aquí se ve el principio; al copiarlo va entero.)", &e.texto[..i]).into()
                }
                None => (&e.texto).into(),
            },
            n if n > 4 => format!("{n} archivos").into(),
            _ => e.rutas.iter().map(nombre).collect::<Vec<_>>().join("\n").into(),
        });
        self.ayudas.estado.replace(Estado::Listo(e));
    }

    fn poner_hoja(&self, estado: i32, titulo: &str, detalle: &str) {
        let h = self.hoja();
        h.set_titulo(titulo.into());
        h.set_detalle(detalle.into());
        h.set_avance(-1.0);
        h.set_traduccion(false);
        h.set_rehaciendo(false);
        h.set_estado(estado);
    }

    fn poner_hoja_de_fallo(&self, por: &str, estado: Estado) {
        // Podía estar abierto el de los idiomas.
        self.ui.global::<Menus>().invoke_cerrar();
        self.poner_hoja(FALLO, "No se pudo", por);
        self.ayudas.estado.replace(estado);
    }

    /// Enter o el botón principal de la hoja.
    fn aceptar_ayuda(&self) {
        match self.ayudas.estado.take() {
            Estado::PorBajar(t) => self.bajar(t),
            Estado::Fallo(t) => self.empezar(t),
            Estado::FalloAlConvertir(e) => self.elegir_formato(e),
            Estado::Listo(e) => {
                self.pegar_elemento(&e);
                // Si no se pudo pegar, el resultado sigue a la vista.
                if self.visible.get() {
                    self.ayudas.estado.replace(Estado::Listo(e));
                }
            }
            otro => drop(self.ayudas.estado.replace(otro)),
        }
    }

    fn quitar_ayuda(&self) {
        self.ayudas.cancelar();
        self.ayudas.traduccion.take();
        let h = self.hoja();
        h.set_estado(NADA);
        h.set_rehaciendo(false);
        h.set_texto("".into());
        h.set_original("".into());
    }

    /// Al cerrar la ventana: lo que está en marcha sigue, y se verá al volver a abrirla.
    pub(super) fn dejar_ayuda(&self) {
        if self.hoja().get_estado() != TRABAJANDO && !self.hoja().get_rehaciendo() {
            self.quitar_ayuda();
        }
    }

    fn copiar_resultado(&self) {
        let r = match &*self.ayudas.estado.borrow() {
            Estado::Listo(e) => portapapeles::escribir(e),
            _ => return,
        };
        self.contar(r.map_or_else(|e| format!("{e:#}"), |()| "Copiado".into()));
    }

    fn guardar_resultado(&self) {
        let t = match &*self.ayudas.estado.borrow() {
            Estado::Listo(e) => e.texto.clone(),
            _ => return,
        };
        self.quitar_ayuda();
        self.guardar_texto(t);
    }

    fn abrir_carpeta(&self) {
        let ruta = match &*self.ayudas.estado.borrow() {
            Estado::Listo(e) => e.rutas.first().cloned(),
            _ => None,
        };
        if let Some(r) = ruta {
            // El Explorador no entiende las comillas que pone Rust.
            let abierto =
                sistema::programa("explorer.exe".as_ref()).raw_arg(format!("/select,\"{}\"", r.display())).spawn();
            if let Err(e) = abierto {
                self.contar(format!("No se pudo abrir la carpeta: {e}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use calco_nucleo::ia::{Transcriptor, Voz};
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn cada_boton_pide_lo_suyo() {
        let d = TempDir::new().unwrap();
        let audio = d.path().join("nota.m4a");
        fs::write(&audio, "x").unwrap();
        let mut a = Ajustes { voz: Voz::Supertonic, ..Default::default() };
        let t = trabajo("traducir", &suelto("hola".into()), &a, d.path()).unwrap();
        assert_eq!(t.peticion, Peticion::Traducir { texto: "hola".into(), de: None, a: None });
        a.traducir_a = Some("fr".into());
        let t = trabajo("traducir", &suelto("hola".into()), &a, d.path()).unwrap();
        assert_eq!(t.peticion, Peticion::Traducir { texto: "hola".into(), de: None, a: Some("fr".into()) });
        let t = trabajo("escuchar", &suelto("hola".into()), &a, d.path()).unwrap();
        assert_eq!(t.peticion, Peticion::Escuchar { texto: "hola".into(), con: Voz::Supertonic });
        assert_eq!(t.clave, "", "leer no deja nada que guardar");

        let e = Elemento { rutas: vec![audio.clone()], ..suelto(String::new()) };
        let uno = trabajo("transcribir", &e, &a, d.path()).unwrap().clave;
        assert_eq!(trabajo("transcribir", &e, &a, d.path()).unwrap().clave, uno);
        a.idioma = Some("en".into());
        let t = trabajo("transcribir", &e, &a, d.path()).unwrap();
        assert_ne!(t.clave, uno, "otro idioma, otro resultado");
        assert!(matches!(t.peticion, Peticion::Transcribir { idioma: Some(i), .. } if i == "en"));
        a.idioma = Some("es".into());
        a.transcriptor = Transcriptor::Cohere;
        assert_ne!(trabajo("transcribir", &e, &a, d.path()).unwrap().clave, uno, "otro modelo, otro resultado");

        let png = d.path().join("x.png");
        fs::write(&png, "png").unwrap();
        let e = Elemento { imagen: Some(png), tipo: Tipo::Imagen, ..suelto(String::new()) };
        assert_eq!(trabajo("texto", &e, &a, d.path()).unwrap().adjunto, b"png");
        assert!(trabajo("bailar", &e, &a, d.path()).is_err());

        let jpg = d.path().join("x.jpg");
        fs::write(&jpg, "jpg").unwrap();
        let e = Elemento { rutas: vec![jpg], miniatura: Some("m".into()), ..suelto(String::new()) };
        let t = trabajo("texto", &e, &a, d.path()).unwrap();
        assert_eq!((&t.adjunto[..], t.clave.starts_with("texto ")), (&b"jpg"[..], true));

        let t = trabajo("fondo", &e, &a, d.path()).unwrap();
        assert_eq!(t.peticion, Peticion::QuitarFondo { carpeta: d.path().into(), nombre: "x sin fondo".into() });
        assert_eq!((&t.adjunto[..], t.clave.as_str()), (&b"jpg"[..], ""));

        let t = trabajo("traer", &suelto("https://a.com/a.mp3".into()), &a, d.path()).unwrap();
        assert_eq!(t.peticion, Peticion::Traer { url: "https://a.com/a.mp3".into(), carpeta: d.path().into() });
    }

    #[test]
    fn cada_par_de_idiomas_se_guarda_aparte() {
        let clave = |de, a| traducir(7, "hola".into(), de, a).clave;
        assert_eq!(clave(None, Some("fr")), "traducir auto fr");
        assert_eq!(clave(Some("en"), Some("fr")), "traducir en fr");
        // La clave de antes no llevaba idiomas: lo que guardó no debe salir como si fuera de otro.
        assert!([clave(None, None), clave(Some("es"), None)].iter().all(|c| c != "traducir"));

        let t = Traduccion { texto: "un\ndeux".into(), de: "en".into(), a: "fr".into() };
        assert_eq!(t.guardada(), "en fr\nun\ndeux");
        assert_eq!(Traduccion::leer(&t.guardada()), Some(t));
        for mala in ["", "hola", "hola que tal\nhola", "en xx\nhola", "en fr"] {
            assert_eq!(Traduccion::leer(mala), None, "{mala}");
        }
    }

    /// Cambiar de idioma dos veces seguidas: solo cuenta la respuesta de la última.
    #[test]
    fn lo_que_llega_tarde_no_se_ensena() {
        let d = TempDir::new().unwrap();
        let a = Ayudas::nuevas(d.path().into(), d.path().into(), Reposo::Cinco).unwrap();
        let pedir = |hacia| {
            a.cancelar();
            let n = a.nuevo_turno();
            a.estado.replace(Estado::Pensando(traducir(1, "hola".into(), None, Some(hacia))));
            n
        };
        let (primero, segundo) = (pedir("fr"), pedir("de"));
        assert!(!a.vale(primero) && a.vale(segundo));
        a.cancelar();
        assert!(!a.vale(segundo), "ni la última, si se cerró la hoja");
    }

    #[test]
    fn si_la_carpeta_no_esta_se_guarda_en_calco_o_en_el_escritorio() {
        let d = TempDir::new().unwrap();
        let (calco, mia, mesa) = (d.path().join("Calco"), d.path().join("mía"), d.path().join("mesa"));
        fs::create_dir(&mia).unwrap();
        fs::create_dir(&mesa).unwrap();
        let donde = |s: &Salida, c: &Path| donde_guardar(s, c, Some(mesa.clone())).unwrap();
        let elegida = Salida::Carpeta(mia.clone());
        assert_eq!((donde(&elegida, &calco), donde(&Salida::Escritorio, &calco)), (mia.clone(), mesa.clone()));
        fs::remove_dir(&mia).unwrap();
        assert_eq!(donde(&elegida, &calco), calco);
        assert!(calco.is_dir() && !mia.exists());
        assert_eq!(donde_guardar(&Salida::Escritorio, &calco, None).unwrap(), calco);
        // Donde iría la de Calco hay un archivo.
        fs::remove_dir(&calco).unwrap();
        fs::write(&calco, "x").unwrap();
        assert_eq!((donde(&elegida, &calco), donde(&Salida::Calco, &calco)), (mesa.clone(), mesa.clone()));
        assert!(donde_guardar(&Salida::Calco, &calco, None).is_err());
    }

    #[test]
    fn md_y_txt_quedan_como_texto() {
        let d = TempDir::new().unwrap();
        let r = d.path().join("a.txt");
        fs::write(&r, "\u{feff}Mañana\r\n").unwrap();
        assert_eq!(convertido(vec![r.clone()], "txt").texto, "Mañana");
        let pdf = convertido(vec![r.clone()], "pdf");
        assert_eq!((pdf.rutas, pdf.texto), (vec![r], String::new()));
    }

    #[test]
    fn un_modelo_en_varios_paquetes_se_nombra_una_vez() {
        let d = TempDir::new().unwrap();
        let p = Peticion::Transcribir { ruta: "a".into(), con: Transcriptor::Tiny, idioma: Some("es".into()) };
        let (faltan, bytes, nombres) = por_bajar(&p, d.path(), None);
        assert_eq!((faltan.len(), nombres), (2, vec!["TinyASR"]));
        assert_eq!(megas(bytes), "35 MB");
    }

    #[test]
    fn solo_se_descarga_lo_que_falta() {
        let (m, casa) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        let p = Peticion::Traducir { texto: "x".into(), de: None, a: None };
        let (faltan, todo, nombres) = por_bajar(&p, m.path(), Some(casa.path()));
        assert_eq!(faltan, [Paquete::Motor, Paquete::Versor]);
        assert_eq!(nombres, ["ONNX Runtime", "VersorMT-EU10"]);
        for a in Paquete::Motor.archivos() {
            let c = Paquete::Motor.carpeta(m.path());
            fs::create_dir_all(&c).unwrap();
            fs::File::create(c.join(a.nombre)).unwrap().set_len(a.bytes).unwrap();
        }
        let (faltan, menos, _) = por_bajar(&p, m.path(), Some(casa.path()));
        assert_eq!(faltan, [Paquete::Versor]);
        assert!(menos < todo && menos > 100_000_000);
        // Las voces de Windows no necesitan nada.
        let p = Peticion::Escuchar { texto: "x".into(), con: Voz::Windows };
        assert_eq!(por_bajar(&p, m.path(), None).1, 0);
    }
}
