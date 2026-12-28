//! Lo que enseña la ventana: filas, medidas y ajustes.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf, Prefix},
    rc::Rc,
};

use anyhow::Result;
use calco_nucleo::{
    Ajustes, Atajo, Color, Diseno, Elemento, Limpieza, MARCA, Medio, Reposo, Salida, Tamano, Tema, Tipo,
    captura::{AjustesCaptura, Escucha, Lado, Modo},
    contraste, en_la_web,
    ia::{Paquete, Transcriptor, Voz},
    idiomas::{VERSOR, paquete_de},
    leer_color, plano,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{
    ComponentHandle, Model,
    winit_030::{WinitWindowAccessor, winit::platform::windows::WindowAttributesExtWindows},
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::*,
        Graphics::Gdi::{CreateRectRgn, SetWindowRgn},
        Storage::FileSystem::GetDriveTypeW,
        System::Registry::*,
        System::WindowsProgramming::DRIVE_REMOTE,
        UI::Controls::MARGINS,
        UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        UI::WindowsAndMessaging::*,
    },
    w,
};

use crate::{
    sistema,
    ui::{self, Principal},
};

/// Un elemento listo para enseñar.
#[derive(Debug, Clone, PartialEq)]
pub struct Fila {
    pub id: i64,
    pub tipo: Tipo,
    /// En un renglón.
    pub texto: String,
    /// Con sus saltos de línea, para el detalle.
    pub muestra: String,
    /// Debajo del texto: medidas y tiempo.
    pub detalle: String,
    pub tiempo: String,
    pub mono: bool,
    pub fijado: bool,
    pub miniatura: Option<PathBuf>,
    /// Falso si el archivo original ya no está.
    pub disponible: bool,
    pub acciones: Vec<(&'static str, &'static str)>,
    /// Un solo audio, que se puede oír aquí.
    pub con_sonido: bool,
}

pub fn fila(e: &Elemento, ahora: i64) -> Fila {
    let muestra = match (e.tipo, e.rutas.len()) {
        (Tipo::Imagen, _) => "Imagen".into(),
        (_, 0 | 1) => e.texto.trim().replace('\r', ""),
        (_, n) => format!("{n} archivos: {}", e.texto.replace('\n', ", ")),
    };
    let tiempo = hace(e.copiado, ahora);
    Fila {
        id: e.id,
        tipo: e.tipo,
        texto: recortar(&muestra.split_whitespace().collect::<Vec<_>>().join(" "), 200),
        muestra: recortar(&muestra, 600),
        detalle: match e.medidas {
            Some((ancho, alto)) => format!("{ancho} × {alto}, {tiempo}"),
            None => tiempo.clone(),
        },
        tiempo,
        mono: e.tipo == Tipo::Comando,
        fijado: e.fijado,
        miniatura: e.miniatura.clone(),
        disponible: e.rutas.iter().chain(&e.imagen).all(|r| esta(r)),
        acciones: Vec::new(),
        con_sonido: e.tipo == Tipo::Audio && e.rutas.len() == 1,
    }
}

/// Lo que se puede hacer con él, además de pegarlo: qué es y cómo se llama.
pub fn acciones(e: &Elemento, convertibles: &HashSet<String>) -> Vec<(&'static str, &'static str)> {
    let suelto = match &e.rutas[..] {
        [r] => r.extension().is_some_and(|x| convertibles.contains(&x.to_string_lossy().to_lowercase())),
        _ => false,
    };
    let (mut v, convierte) = match e.tipo {
        Tipo::Texto => (vec![("traducir", "Traducir"), ("escuchar", "Escuchar")], false),
        Tipo::Enlace => match en_la_web(&e.texto) {
            Some(Medio::Imagen) => (vec![("traer", "Traer imagen")], false),
            Some(Medio::Audio) => (vec![("traer", "Traer audio")], false),
            None => (vec![], false),
        },
        Tipo::Archivo if e.miniatura.is_some() => (vec![("texto", "Sacar texto")], suelto),
        Tipo::Comando => (vec![], false),
        Tipo::Html => (vec![("traducir", "Traducir")], !convertibles.is_empty()),
        Tipo::Imagen => (vec![("texto", "Sacar texto")], !convertibles.is_empty()),
        Tipo::Audio if e.rutas.len() == 1 => (vec![("transcribir", "Transcribir")], suelto),
        Tipo::Audio | Tipo::Archivo => (vec![], suelto),
    };
    if convierte {
        v.push(("convertir", "Convertir"));
    } else if e.miniatura.is_some() {
        // Con Filee está entre los formatos; no lo necesita.
        v.push(("fondo", "Quitar fondo"));
    }
    v
}

/// Las rutas de red no se miran: si el servidor no responde, la ventana se quedaría parada.
fn esta(r: &Path) -> bool {
    de_red(r) || r.exists()
}

pub(crate) fn de_red(r: &Path) -> bool {
    match r.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                let raiz = [u16::from(d), b':'.into(), b'\\'.into(), 0];
                unsafe { GetDriveTypeW(raiz.as_ptr()) == DRIVE_REMOTE }
            }
            _ => true,
        },
        _ => false,
    }
}

fn recortar(t: &str, max: usize) -> String {
    match t.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t.into(),
    }
}

/// Cuánto hace que se copió.
pub fn hace(copiado: i64, ahora: i64) -> String {
    let min = (ahora - copiado).max(0) / 60_000;
    match (min, min / 60, min / (24 * 60)) {
        (0, _, _) => "Ahora".into(),
        (m, 0, _) => format!("{m} min"),
        (_, h, 0) => format!("{h} h"),
        (_, _, 1) => "Ayer".into(),
        (_, _, d) => format!("{d} días"),
    }
}

/// Ancho y alto de la ventana, en puntos.
pub fn lados(t: Tamano) -> (f32, f32) {
    match t {
        Tamano::S => (320.0, 430.0),
        Tamano::M => (364.0, 500.0),
        Tamano::L => (410.0, 580.0),
    }
}

/// Posición y alto de cada fila, en puntos, sin contar las acciones de la elegida.
pub fn medidas(filas: &[Fila], d: Diseno, t: Tamano) -> Vec<(f32, f32)> {
    const HUECO: f32 = 6.0;
    let mut y = 0.0;
    let ancho_texto = lados(t).0 - 96.0;
    filas
        .iter()
        .map(|f| {
            let letra = if f.mono { 7.4 } else { 6.6 };
            let dos_renglones = f.muestra.contains('\n') || f.muestra.chars().count() as f32 * letra > ancho_texto;
            let (alto, hueco) = match d {
                Diseno::Foco => (33.0, 0.0),
                Diseno::Lista if f.miniatura.is_some() => (62.0, HUECO),
                Diseno::Lista if dos_renglones => (76.0, HUECO),
                Diseno::Lista => (57.0, HUECO),
            };
            let desde = y;
            y += alto + hueco;
            (desde, alto)
        })
        .collect()
}

/// Aplica una opción elegida en Ajustes. Falso si no existe o ya estaba puesta.
pub fn cambiar(a: &mut Ajustes, clave: &str, valor: &str) -> bool {
    let antes = a.clone();
    match (clave, valor) {
        ("diseno", "lista") => a.diseno = Diseno::Lista,
        ("diseno", "foco") => a.diseno = Diseno::Foco,
        ("tema", "windows") => a.tema = Tema::Windows,
        ("tema", "oscuro") => a.tema = Tema::Oscuro,
        ("tema", "claro") => a.tema = Tema::Claro,
        ("tamano", "s") => a.tamano = Tamano::S,
        ("tamano", "m") => a.tamano = Tamano::M,
        ("tamano", "l") => a.tamano = Tamano::L,
        ("limpieza", "apagar") => a.limpieza = Limpieza::AlApagar,
        ("limpieza", "dia") => a.limpieza = Limpieza::CadaDia,
        // Volver a pulsarla no debe cambiar los días que ya se eligieron.
        ("limpieza", "dias") if matches!(a.limpieza, Limpieza::CadaDias(_)) => {}
        ("limpieza", "dias") => a.limpieza = Limpieza::CadaDias(3),
        ("dias", n) => match n.parse::<u8>() {
            Ok(n) => a.limpieza = Limpieza::CadaDias(n.clamp(2, 7)),
            Err(_) => return false,
        },
        ("transcriptor", "tiny") => a.poner_transcriptor(Transcriptor::Tiny),
        ("transcriptor", "whistle") => a.poner_transcriptor(Transcriptor::Whistle),
        ("transcriptor", "cohere") => a.poner_transcriptor(Transcriptor::Cohere),
        ("idioma", "auto") if a.transcriptor.automatico() => a.idioma = None,
        ("idioma", c) if a.transcriptor.idiomas().iter().any(|i| i.codigo == c) => a.idioma = Some(c.into()),
        ("traducir_a", c) if VERSOR.iter().any(|i| i.codigo == c) => a.traducir_a = Some(c.into()),
        ("color", "calco") => a.color = Color::Calco,
        ("color", "windows") => a.color = Color::Windows,
        ("color", c) => match leer_color(c) {
            Some(MARCA) => a.color = Color::Calco,
            Some(c) => a.color = Color::Otro(c),
            None => return false,
        },
        ("voz", "windows") => a.voz = Voz::Windows,
        ("voz", "supertonic") => a.voz = Voz::Supertonic,
        ("reposo", "0") => a.reposo = Reposo::AlTerminar,
        ("reposo", "2") => a.reposo = Reposo::Dos,
        ("reposo", "5") => a.reposo = Reposo::Cinco,
        ("reposo", "15") => a.reposo = Reposo::Quince,
        ("salida", "calco") => a.salida = Salida::Calco,
        ("salida", "escritorio") => a.salida = Salida::Escritorio,
        ("salida", carpeta) if Path::new(carpeta).is_absolute() => a.salida = Salida::Carpeta(carpeta.into()),
        ("arranque", "si") if a.arranque.is_none() => {}
        ("arranque", "si" | "no") => a.arranque = Some(valor == "si"),
        ("atajo", "winv") => a.atajo = Some(Atajo::WinV),
        ("atajo", "ctrlaltv") => a.atajo = Some(Atajo::CtrlAltV),
        (c, v) if c.starts_with("captura-") => return cambiar_captura(&mut a.captura, c, v),
        _ => return false,
    }
    *a != antes
}

/// Las de capturar audio.
fn cambiar_captura(a: &mut AjustesCaptura, clave: &str, valor: &str) -> bool {
    let antes = a.clone();
    match (clave, valor) {
        ("captura-modo", "portapapeles") => a.modo = Modo::Portapapeles,
        ("captura-modo", "reunion") => a.modo = Modo::Reunion,
        ("captura-escucha", v) => {
            let e = match v {
                "pc" => Escucha::Pc,
                "microfono" => Escucha::Microfono,
                "ambos" => Escucha::Ambos,
                _ => return false,
            };
            // Cada modo recuerda la suya.
            match a.modo {
                Modo::Portapapeles => a.escucha_portapapeles = e,
                Modo::Reunion => a.escucha_reunion = e,
            }
        }
        ("captura-tope", "1" | "3" | "5") => a.tope = valor.parse().unwrap_or(5),
        ("captura-cada", "15" | "30" | "60") => a.cada = valor.parse().unwrap_or(30),
        ("captura-carpeta", "escritorio") => a.carpeta = None,
        ("captura-carpeta", c) if Path::new(c).is_absolute() => a.carpeta = Some(c.into()),
        ("captura-mientras", "indicador" | "marcador") => a.marcador = valor == "marcador",
        ("captura-lado", "izquierda" | "derecha") => {
            a.lado = if valor == "derecha" { Lado::Derecha } else { Lado::Izquierda };
            // El sitio al que se arrastró era del otro lado.
            if a.lado != antes.lado {
                a.sitio = None;
            }
        }
        _ => return false,
    }
    *a != antes
}

/// Una lista de botones: qué es cada uno y cómo se llama.
pub fn opciones(v: impl Iterator<Item = (String, String)>) -> slint::ModelRc<ui::Opcion> {
    let una = |(valor, nombre): (String, String)| ui::Opcion {
        valor: valor.into(),
        nombre: nombre.into(),
        nota: Default::default(),
    };
    slint::ModelRc::new(slint::VecModel::from(v.map(una).collect::<Vec<_>>()))
}

/// Los idiomas que se ofrecen: los que hay a mano, o `todos`.
pub fn idiomas(a: &Ajustes, modelos: &Path, todos: bool) -> Vec<ui::Opcion> {
    let una = |valor: &str, nombre: &str, nota: String| ui::Opcion {
        valor: valor.into(),
        nombre: nombre.into(),
        nota: nota.into(),
    };
    let lista = a.transcriptor.idiomas();
    if a.transcriptor.automatico() {
        let auto = una("auto", "Automático", String::new());
        return std::iter::once(auto).chain(lista.iter().map(|i| una(i.codigo, i.nombre, String::new()))).collect();
    }
    const SIEMPRE: [&str; 4] = ["es", "en", "pt", "it"];
    // Un paquete lleva varios idiomas: se mira una vez cada uno.
    let mut vistos = HashMap::new();
    let mut puesto = |p: Paquete| *vistos.entry(p).or_insert_with(|| p.faltan(modelos).is_empty());
    // Lo que comparten todos se baja con el primero.
    let comun: u64 = Paquete::TinyComun.faltan(modelos).iter().map(|a| a.descarga()).sum();
    let mut v = Vec::new();
    for i in lista {
        let Some(p) = paquete_de(i.codigo) else { continue };
        let esta = puesto(p);
        if !(todos || esta || SIEMPRE.contains(&i.codigo) || a.idioma.as_deref() == Some(i.codigo)) {
            continue;
        }
        let nota = if esta {
            "Descargado".into()
        } else {
            let megas = (comun + p.archivos().map(|a| a.descarga()).sum::<u64>()).div_ceil(1_000_000);
            let otros: Vec<_> = lista.iter().filter(|o| *o != i && paquete_de(o.codigo) == Some(p)).collect();
            match otros[..] {
                [o] => format!("{megas} MB, junto con {}", o.nombre.to_lowercase()),
                _ => format!("{megas} MB"),
            }
        };
        v.push(una(i.codigo, i.nombre, nota));
    }
    if !todos {
        // Los cuatro de siempre, primero.
        v.sort_by_key(|o| SIEMPRE.iter().position(|s| o.valor == *s).unwrap_or(SIEMPRE.len()));
        v.push(una("mas", "Más idiomas…", format!("{} en total, por paquetes", lista.len())));
    }
    v
}

/// Los idiomas entre los que se traduce. Para el origen, también detectarlo; para el destino,
/// todos menos el de `origen`.
pub fn idiomas_al_traducir(origen: Option<&str>) -> slint::ModelRc<ui::Opcion> {
    let auto = origen.is_none().then(|| ("auto".into(), "Detectar idioma".into()));
    let hay = VERSOR.iter().filter(|i| Some(i.codigo) != origen);
    opciones(auto.into_iter().chain(hay.map(|i| (i.codigo.into(), i.nombre.into()))))
}

/// Prepara Slint: sin botón en la barra de tareas y con fondo translúcido.
pub fn preparar_slint() -> Result<()> {
    slint::BackendSelector::new()
        .with_winit_window_attributes_hook(|a| {
            a.with_skip_taskbar(true).with_transparent(true).with_active(!SIN_ACTIVAR.get())
        })
        .select()?;
    Ok(())
}

thread_local! {
    static SIN_ACTIVAR: Cell<bool> = const { Cell::new(false) };
}

/// Crea una ventana que al aparecer no se queda con el foco.
pub(crate) fn sin_activar<V: ComponentHandle>(
    nueva: impl FnOnce() -> Result<V, slint::PlatformError>,
) -> Result<V, slint::PlatformError> {
    SIN_ACTIVAR.set(true);
    let v = nueva();
    if let Ok(v) = &v {
        // Slint prepara la ventana la primera vez que se le pide.
        v.window();
    }
    SIN_ACTIVAR.set(false);
    v
}

/// Tampoco al pulsarla. Siempre encima y fuera de Alt + Tab.
pub(crate) fn sin_foco(h: HWND) {
    const COMO: u32 = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    unsafe {
        SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) | COMO as isize);
        SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Deja a la vista, y al ratón, solo este trozo de arriba de la ventana.
pub(crate) fn cinta(h: HWND, desde: i32, (ancho, alto): (i32, i32)) {
    // Desde aquí la región es de Windows.
    unsafe { SetWindowRgn(h, CreateRectRgn(desde, 0, desde + ancho, alto), 1) };
}

/// Mientras exista esta ventana, al apagar Windows se guarda lo que se esté capturando.
/// `recortada` si va a llevar [`cinta`]: entonces Windows le pintaría encima una barra de título.
pub(crate) fn vigilar(h: HWND, recortada: bool) {
    unsafe extern "system" fn mirar(h: HWND, m: u32, w: usize, l: isize, id: usize, recortada: usize) -> isize {
        unsafe {
            match m {
                // El nombre y el icono ya los tiene; ponerlos otra vez también la pinta.
                WM_NCPAINT | WM_SETTEXT | WM_SETICON if recortada != 0 => return 0,
                // Con -1 no la repinta.
                WM_NCACTIVATE if recortada != 0 => return DefSubclassProc(h, m, w, -1),
                WM_ENDSESSION if w != 0 => crate::app::apagar(),
                WM_NCDESTROY => {
                    RemoveWindowSubclass(h, Some(mirar), id);
                }
                _ => {}
            }
            DefSubclassProc(h, m, w, l)
        }
    }
    unsafe { SetWindowSubclass(h, Some(mirar), 1, recortada.into()) };
}

/// Lleva los datos del núcleo a la ventana.
pub struct Vista {
    ui: slint::Weak<Principal>,
    filas: Rc<RefCell<Vec<Fila>>>,
    ajustes: RefCell<Ajustes>,
    /// Las extensiones que se pueden convertir. Vacío si no está Filee.
    convertibles: RefCell<HashSet<String>>,
}

impl Vista {
    pub fn nueva(ui: &Principal) -> Vista {
        let filas: Rc<RefCell<Vec<Fila>>> = Rc::default();
        let f = filas.clone();
        ui.global::<ui::Acciones>().on_miniatura(move |id| {
            let ruta = f.borrow().iter().find(|f| f.id == i64::from(id)).and_then(|f| f.miniatura.clone());
            ruta.and_then(|r| slint::Image::load_from_path(&r).ok()).unwrap_or_default()
        });
        // Slint manda las teclas especiales como caracteres de control o de uso privado.
        ui.on_es_letra(|t| {
            t.chars().next().is_some_and(|c| !c.is_control() && !('\u{E000}'..='\u{F8FF}').contains(&c))
        });
        let opciones = ui.global::<ui::Opciones>();
        opciones.on_posicion(|v, valor| v.iter().position(|o| o.valor == valor).map_or(-1, |i| i as i32));
        opciones.on_saltar(|v, desde, letra| {
            let (n, letra) = (v.row_count(), plano(&letra));
            let empieza = |i: &usize| v.row_data(*i).is_some_and(|o| plano(&o.nombre).starts_with(&letra));
            (1..=n).map(|k| (desde as usize + k) % n).find(empieza).map_or(desde, |i| i as i32)
        });
        opciones.on_codigo(|c| codigo(c).into());
        opciones.on_es_color(|t| leer_color(&t).is_some());
        let debil = ui.as_weak();
        opciones.on_probar_color(move |c| {
            let (Some(ui), Some(c)) = (debil.upgrade(), leer_color(&codigo(c))) else { return };
            let t = ui.global::<ui::Tema>();
            let (en_oscuro, en_claro) = Color::Otro(c).acentos(None);
            t.set_acento(pintura(if t.get_oscuro() { en_oscuro } else { en_claro }));
        });
        Vista { ui: ui.as_weak(), filas, ajustes: RefCell::default(), convertibles: RefCell::default() }
    }

    /// Cambia los elementos que se ven. Sigue elegido el mismo, aunque cambie de sitio; con
    /// el primero elegido, lo sigue estando el primero.
    pub fn poner(&self, elementos: Vec<Elemento>, ahora: i64) {
        let elegido = self.ui.upgrade().map_or(0, |ui| ui.get_elegido().max(0) as usize);
        let id = if elegido > 0 { self.filas.borrow().get(elegido).map(|f| f.id) } else { None };
        *self.filas.borrow_mut() = elementos
            .iter()
            .map(|e| Fila { acciones: acciones(e, &self.convertibles.borrow()), ..fila(e, ahora) })
            .collect();
        self.colocar();
        if let Some(id) = id {
            self.elegir(id);
        }
    }

    /// Elige un elemento por su id, si se ve.
    pub fn elegir(&self, id: i64) {
        if let (Some(ui), Some(i)) = (self.ui.upgrade(), self.filas.borrow().iter().position(|f| f.id == id)) {
            ui.set_elegido(i as i32);
        }
    }

    /// Lo que Filee sabe leer. Se verá la próxima vez que se pongan los elementos.
    pub fn poner_convertibles(&self, c: HashSet<String>) {
        self.convertibles.replace(c);
    }

    fn colocar(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (filas, a) = (self.filas.borrow(), self.ajustes.borrow());
        let de = |(f, (y, alto)): (&Fila, (f32, f32))| ui::Fila {
            id: f.id as i32,
            icono: if f.miniatura.is_some() { Tipo::Imagen } else { f.tipo } as i32,
            texto: (&f.texto).into(),
            muestra: (&f.muestra).into(),
            detalle: (&f.detalle).into(),
            tiempo: (&f.tiempo).into(),
            mono: f.mono,
            fijado: f.fijado,
            con_miniatura: f.miniatura.is_some(),
            con_sonido: f.con_sonido,
            disponible: f.disponible,
            guardable: matches!(f.tipo, Tipo::Texto | Tipo::Comando | Tipo::Enlace | Tipo::Html),
            acciones: opciones(f.acciones.iter().map(|&(v, n)| (v.into(), n.into()))),
            y,
            alto,
        };
        let modelo: Vec<ui::Fila> = filas.iter().zip(medidas(&filas, a.diseno, a.tamano)).map(de).collect();
        let ultimo = modelo.len().saturating_sub(1) as i32;
        ui.set_filas(slint::ModelRc::new(slint::VecModel::from(modelo)));
        ui.set_elegido(ui.get_elegido().clamp(0, ultimo));
    }

    pub fn poner_ajustes(&self, a: &Ajustes) {
        let Some(ui) = self.ui.upgrade() else { return };
        *self.ajustes.borrow_mut() = a.clone();
        let o = ui.global::<ui::Opciones>();
        o.set_diseno(if a.diseno == Diseno::Lista { "lista" } else { "foco" }.into());
        o.set_tema(match a.tema {
            Tema::Windows => "windows".into(),
            Tema::Oscuro => "oscuro".into(),
            Tema::Claro => "claro".into(),
        });
        o.set_tamano(match a.tamano {
            Tamano::S => "s".into(),
            Tamano::M => "m".into(),
            Tamano::L => "l".into(),
        });
        let (limpieza, dias) = match a.limpieza {
            Limpieza::AlApagar => ("apagar", 3),
            Limpieza::CadaDia => ("dia", 3),
            Limpieza::CadaDias(d) => ("dias", d),
        };
        o.set_limpieza(limpieza.into());
        o.set_dias(dias.into());
        o.set_atajo(match a.atajo {
            Some(Atajo::WinV) => "winv".into(),
            Some(Atajo::CtrlAltV) => "ctrlaltv".into(),
            None => "".into(),
        });
        o.set_transcriptor(match a.transcriptor {
            Transcriptor::Tiny => "tiny".into(),
            Transcriptor::Whistle => "whistle".into(),
            Transcriptor::Cohere => "cohere".into(),
        });
        let idioma = a.idioma.as_deref().unwrap_or("auto");
        let nombre = a.transcriptor.idiomas().iter().find(|i| i.codigo == idioma).map_or("Automático", |i| i.nombre);
        o.set_idioma(idioma.into());
        o.set_idioma_nombre(nombre.into());
        o.set_voz(if a.voz == Voz::Supertonic { "supertonic" } else { "windows" }.into());
        let windows = sistema::acento_de_windows();
        o.set_color(match a.color {
            Color::Calco => "calco".into(),
            Color::Windows => "windows".into(),
            Color::Otro(c) => codigo(pintura(c)).into(),
        });
        o.set_color_elegido(pintura(a.color.elegido(windows)));
        let suyo = Color::Windows.elegido(windows);
        o.set_color_windows(pintura(suyo));
        o.set_sobre_windows(pintura(if contraste(suyo, 0xffffff) >= 2.5 { 0xffffff } else { 0x1a1b1e }));
        o.set_version(env!("CARGO_PKG_VERSION").into());
        o.set_arranque(if a.arranque.unwrap_or(true) { "si" } else { "no" }.into());
        let (salida, donde) = match &a.salida {
            Salida::Calco => ("calco", "En tu lista de Calco y en Descargas, carpeta Calco".into()),
            Salida::Escritorio => ("escritorio", "En el Escritorio".into()),
            Salida::Carpeta(c) => ("otra", c.display().to_string()),
        };
        o.set_salida(salida.into());
        o.set_salida_donde(donde.into());
        o.set_reposo(a.reposo.minutos().to_string().into());
        let c = &a.captura;
        o.set_captura_modo(if c.modo == Modo::Reunion { "reunion" } else { "portapapeles" }.into());
        o.set_captura_escucha(match c.escucha() {
            Escucha::Pc => "pc".into(),
            Escucha::Microfono => "microfono".into(),
            Escucha::Ambos => "ambos".into(),
        });
        o.set_captura_tope(c.tope.to_string().into());
        o.set_captura_cada(c.cada.to_string().into());
        o.set_captura_carpeta(if c.carpeta.is_some() { "otra" } else { "escritorio" }.into());
        o.set_captura_carpeta_nombre(match &c.carpeta {
            Some(c) => recortar(&c.file_name().unwrap_or(c.as_os_str()).to_string_lossy(), 22).into(),
            None => "Escritorio".into(),
        });
        o.set_captura_mientras(if c.marcador { "marcador" } else { "indicador" }.into());
        o.set_captura_lado(if c.lado == Lado::Derecha { "derecha" } else { "izquierda" }.into());
        let (ancho, alto) = lados(a.tamano);
        ui.set_ancho(ancho);
        ui.set_alto(alto);
        tenir(&ui.global::<ui::Tema>(), a);
        self.colocar();
    }

    /// Bordes redondeados, fondo acrílico y sin los botones de Windows. Con la ventana ya creada.
    pub fn vestir(&self, a: &Ajustes) {
        let Some(h) = self.ui.upgrade().and_then(|ui| hwnd(ui.window())) else { return };
        let poner = |atributo: i32, valor: i32| unsafe {
            DwmSetWindowAttribute(h, atributo as u32, (&raw const valor).cast(), size_of::<i32>() as u32);
        };
        enmarcar(h);
        poner(DWMWA_USE_IMMERSIVE_DARK_MODE, oscuro(a.tema).into());
        poner(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW);
    }
}

/// El tema y el color. Cada ventana tiene los suyos: hay que ponérselos al abrirla y al cambiarlos.
pub(crate) fn tenir(t: &ui::Tema, a: &Ajustes) {
    let oscuro = oscuro(a.tema);
    let (en_oscuro, en_claro) = a.color.acentos(sistema::acento_de_windows());
    t.set_oscuro(oscuro);
    t.set_acento(pintura(if oscuro { en_oscuro } else { en_claro }));
}

/// Como se escribe: «#RRGGBB».
fn codigo(c: slint::Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue())
}

fn pintura(c: u32) -> slint::Color {
    slint::Color::from_argb_encoded(0xff00_0000 | c)
}

/// El marco de las ventanas de Calco: sin los botones de Windows y con las esquinas redondas.
pub(crate) fn enmarcar(h: HWND) {
    unsafe {
        // Sin esto asoman los botones de cerrar y ampliar por debajo del acrílico.
        SetWindowLongPtrW(h, GWL_STYLE, GetWindowLongPtrW(h, GWL_STYLE) & !(WS_SYSMENU as isize));
        let todo = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        DwmExtendFrameIntoClientArea(h, &todo);
    }
    redondear(h, true);
}

pub(crate) fn redondear(h: HWND, si: bool) {
    let valor = if si { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
    let bytes = size_of_val(&valor) as u32;
    unsafe { DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const valor).cast(), bytes) };
}

pub fn hwnd(v: &slint::Window) -> Option<HWND> {
    v.with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    })
    .flatten()
}

pub(crate) fn oscuro(t: Tema) -> bool {
    match t {
        Tema::Oscuro => true,
        Tema::Claro => false,
        Tema::Windows => {
            let (mut claro, mut n) = (0u32, 4u32);
            let r = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                    w!("AppsUseLightTheme"),
                    RRF_RT_REG_DWORD,
                    std::ptr::null_mut(),
                    (&raw mut claro).cast(),
                    &mut n,
                )
            };
            // Si no se puede saber, Windows viene en claro.
            r == 0 && claro == 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;
    const H: i64 = 60 * MIN;

    fn elemento(tipo: Tipo, texto: &str) -> Elemento {
        Elemento {
            id: 7,
            tipo,
            texto: texto.into(),
            html: None,
            imagen: None,
            miniatura: None,
            medidas: None,
            rutas: vec![],
            fijado: false,
            copiado: 0,
        }
    }

    #[test]
    fn las_rutas_de_red_no_se_miran() {
        assert!(de_red(Path::new(r"\\servidor\carpeta\a.txt")));
        assert!(!de_red(Path::new(r"C:\Windows\win.ini")));
        assert!(esta(Path::new(r"C:\Windows")) && !esta(Path::new(r"C:\no\existe")));
    }

    #[test]
    fn repetir_la_opcion_puesta_no_cambia_nada() {
        let mut a = Ajustes { limpieza: Limpieza::CadaDias(7), atajo: Some(Atajo::CtrlAltV), ..Default::default() };
        let antes = a.clone();
        assert!(!cambiar(&mut a, "limpieza", "dias"), "ya estaba en «Cada varios días»");
        assert!(!cambiar(&mut a, "atajo", "ctrlaltv"));
        assert_eq!(a, antes);
    }

    #[test]
    fn el_idioma_se_elige_entre_los_del_modelo() {
        let mut a = Ajustes::default();
        assert!(!cambiar(&mut a, "idioma", "auto"), "TinyASR necesita uno");
        assert!(!cambiar(&mut a, "idioma", "xx"));
        assert!(cambiar(&mut a, "idioma", "ja"));
        assert!(cambiar(&mut a, "transcriptor", "whistle"));
        assert_eq!(a.idioma, None);
        assert!(!cambiar(&mut a, "idioma", "ja"));
        assert!(cambiar(&mut a, "idioma", "fr"));
        assert!(cambiar(&mut a, "reposo", "0"));
        assert_eq!((a.idioma.as_deref(), a.reposo), (Some("fr"), Reposo::AlTerminar));
    }

    #[test]
    fn los_idiomas_a_mano_y_todos() {
        let d = tempfile::TempDir::new().unwrap();
        let mut a = Ajustes::default();
        let ver = |a: &Ajustes, todos| {
            idiomas(a, d.path(), todos)
                .into_iter()
                .map(|o| (o.valor.into(), o.nota.into()))
                .collect::<Vec<(String, String)>>()
        };
        let codigos = |v: &[(String, String)]| v.iter().map(|o| o.0.clone()).collect::<Vec<_>>().join(" ");
        let v = ver(&a, false);
        assert_eq!((codigos(&v).as_str(), v[0].1.as_str()), ("es en pt it mas", "35 MB"));
        // El elegido se ve aunque no esté descargado; los descargados, también.
        a.idioma = Some("ja".into());
        let p = paquete_de("fr").unwrap();
        std::fs::create_dir_all(p.carpeta(d.path())).unwrap();
        for f in p.archivos() {
            std::fs::File::create(p.carpeta(d.path()).join(f.nombre)).unwrap().set_len(f.bytes).unwrap();
        }
        let v = ver(&a, false);
        assert_eq!(codigos(&v), "es en pt it de fr ja mas");
        assert_eq!((v[4].1.as_str(), v[6].1.as_str()), ("Descargado", "42 MB"));
        // Lo común a todos solo se cuenta mientras falta, como en la hoja de descarga.
        let comun = Paquete::TinyComun;
        std::fs::create_dir_all(comun.carpeta(d.path())).unwrap();
        for f in comun.archivos() {
            std::fs::File::create(comun.carpeta(d.path()).join(f.nombre)).unwrap().set_len(f.bytes).unwrap();
        }
        assert_eq!(ver(&a, false)[0].1, "33 MB");
        let todos = ver(&a, true);
        assert_eq!(todos.len(), a.transcriptor.idiomas().len());
        assert!(todos.contains(&("tr".into(), "32 MB, junto con azerí".into())));
        a.poner_transcriptor(Transcriptor::Whistle);
        assert_eq!(codigos(&ver(&a, false)), "auto de es fr en it nl pl");
    }

    #[test]
    fn los_idiomas_al_traducir() {
        let ver = |origen| idiomas_al_traducir(origen).iter().map(|o| o.valor.into()).collect::<Vec<String>>();
        assert_eq!(ver(None).join(" "), "auto es en de fr el it nl pl pt ro");
        assert_eq!(ver(Some("es")).join(" "), "en de fr el it nl pl pt ro");
        let mut a = Ajustes::default();
        assert!(cambiar(&mut a, "traducir_a", "fr") && !cambiar(&mut a, "traducir_a", "auto"));
        assert_eq!(a.traducir_a.as_deref(), Some("fr"));
    }

    #[test]
    fn hace_en_palabras() {
        for (ms, t) in [
            (-5, "Ahora"),
            (59_999, "Ahora"),
            (MIN, "1 min"),
            (59 * MIN + 59_000, "59 min"),
            (H, "1 h"),
            (23 * H + 59 * MIN, "23 h"),
            (24 * H, "Ayer"),
            (47 * H, "Ayer"),
            (48 * H, "2 días"),
            (3 * 24 * H, "3 días"),
        ] {
            assert_eq!(hace(1000, 1000 + ms), t, "{ms}");
        }
    }

    #[test]
    fn la_fila_de_una_imagen() {
        let e = Elemento { medidas: Some((1077, 595)), ..elemento(Tipo::Imagen, "") };
        let f = fila(&e, 4 * MIN);
        assert_eq!((f.texto.as_str(), f.detalle.as_str(), f.tiempo.as_str()), ("Imagen", "1077 × 595, 4 min", "4 min"));
    }

    #[test]
    fn la_fila_de_un_texto_cabe_en_un_renglon() {
        let f = fila(&elemento(Tipo::Comando, "\r\n  cargo test\r\n\tcargo   build "), 0);
        assert_eq!((f.texto.as_str(), f.detalle.as_str(), f.mono), ("cargo test cargo build", "Ahora", true));
        assert_eq!(f.muestra, "cargo test\n\tcargo   build");
        let f = fila(&elemento(Tipo::Texto, &"ñ".repeat(5000)), 0);
        assert!(f.texto.chars().count() <= 201 && f.muestra.chars().count() <= 601 && !f.mono);
    }

    #[test]
    fn varios_archivos_se_cuentan() {
        let mut e = elemento(Tipo::Archivo, "a.txt\nb.txt");
        e.rutas = vec!["C:/a.txt".into(), "C:/b.txt".into()];
        assert_eq!(fila(&e, 0).texto, "2 archivos: a.txt, b.txt");
    }

    #[test]
    fn un_archivo_que_ya_no_existe() {
        let d = tempfile::TempDir::new().unwrap();
        let ruta = d.path().join("nota.m4a");
        let e = Elemento { rutas: vec![ruta.clone()], ..elemento(Tipo::Audio, "nota.m4a") };
        assert!(!fila(&e, 0).disponible);
        std::fs::write(&ruta, "x").unwrap();
        assert!(fila(&e, 0).disponible);
        assert!(fila(&elemento(Tipo::Texto, "a"), 0).disponible);
    }

    #[test]
    fn las_filas_no_se_pisan() {
        let corta = fila(&elemento(Tipo::Texto, "corta"), 0);
        let larga = fila(&elemento(Tipo::Texto, &"palabra ".repeat(20)), 0);
        let filas = [corta, larga];
        assert_eq!(medidas(&filas, Diseno::Foco, Tamano::M), [(0.0, 33.0), (33.0, 33.0)]);
        let l = medidas(&filas, Diseno::Lista, Tamano::M);
        assert!(l[1].0 > l[0].0 + l[0].1 && l[1].1 > l[0].1, "{l:?}");
    }

    #[test]
    fn cada_opcion_cambia_su_ajuste() {
        let mut a = Ajustes::default();
        for (c, v) in [("diseno", "lista"), ("tema", "claro"), ("tamano", "l"), ("limpieza", "dias"), ("dias", "9")] {
            assert!(cambiar(&mut a, c, v), "{c}");
        }
        assert_eq!((a.diseno, a.tema, a.tamano), (Diseno::Lista, Tema::Claro, Tamano::L));
        assert_eq!(a.limpieza, Limpieza::CadaDias(7));
        assert!(cambiar(&mut a, "limpieza", "apagar") && cambiar(&mut a, "atajo", "ctrlaltv"));
        assert_eq!((a.limpieza, a.atajo), (Limpieza::AlApagar, Some(Atajo::CtrlAltV)));
        assert!(!cambiar(&mut a, "salida", "calco") && cambiar(&mut a, "salida", "escritorio"));
        assert_eq!(a.salida, Salida::Escritorio);
        assert!(!cambiar(&mut a, "salida", "otra") && cambiar(&mut a, "salida", "C:\\Año ñ"));
        assert_eq!(a.salida, Salida::Carpeta("C:\\Año ñ".into()));
        assert!(!cambiar(&mut a, "arranque", "si"), "ya arrancaba con Windows");
        assert!(cambiar(&mut a, "arranque", "no") && a.arranque == Some(false));
        for (v, c) in [
            ("windows", Color::Windows),
            ("#D9a21b", Color::Otro(0xd9a21b)),
            ("#e4572e", Color::Calco),
            ("000000", Color::Otro(0)),
            ("calco", Color::Calco),
        ] {
            assert!(cambiar(&mut a, "color", v) || c == Color::Calco, "{v}");
            assert_eq!(a.color, c);
        }
        assert!(!cambiar(&mut a, "color", "#fff") && !cambiar(&mut a, "color", "morado"));
        let antes = a.clone();
        assert!(!cambiar(&mut a, "tema", "morado") && !cambiar(&mut a, "nada", "x"));
        assert_eq!(a, antes);
    }

    #[test]
    fn lo_de_la_captura_se_cambia() {
        let mut a = Ajustes::default();
        assert!(cambiar(&mut a, "captura-escucha", "ambos") && cambiar(&mut a, "captura-modo", "reunion"));
        assert!(cambiar(&mut a, "captura-escucha", "pc"));
        assert_eq!((a.captura.escucha_portapapeles, a.captura.escucha_reunion), (Escucha::Ambos, Escucha::Pc));
        assert!(cambiar(&mut a, "captura-tope", "1") && cambiar(&mut a, "captura-cada", "60"));
        assert!(cambiar(&mut a, "captura-mientras", "marcador") && cambiar(&mut a, "captura-carpeta", "C:\\Actas"));
        a.captura.sitio = Some(0.5);
        assert!(cambiar(&mut a, "captura-lado", "derecha"));
        assert_eq!((a.captura.sitio, a.captura.tope, a.captura.cada), (None, 1, 60));
        let antes = a.clone();
        for (c, v) in [("tope", "2"), ("cada", "0"), ("lado", "arriba"), ("carpeta", "Actas"), ("nada", "")] {
            assert!(!cambiar(&mut a, &format!("captura-{c}"), v), "{c}");
        }
        assert_eq!(a, antes);
        assert!(cambiar(&mut a, "captura-carpeta", "escritorio") && a.captura.carpeta.is_none());
    }

    #[test]
    fn cada_tipo_ofrece_lo_suyo() {
        let de = |tipo, rutas: &[&str], c: &[&str]| {
            let e = Elemento { rutas: rutas.iter().map(PathBuf::from).collect(), ..elemento(tipo, "x") };
            let c = c.iter().map(|c| c.to_string()).collect();
            acciones(&e, &c).into_iter().map(|a| a.0).collect::<Vec<_>>().join(" ")
        };
        let con = &["png", "m4a", "docx"][..];
        assert_eq!(de(Tipo::Texto, &[], con), "traducir escuchar");
        assert_eq!(de(Tipo::Comando, &[], con) + &de(Tipo::Enlace, &[], con), "");
        assert_eq!(de(Tipo::Html, &[], con), "traducir convertir");
        assert_eq!(de(Tipo::Imagen, &[], con), "texto convertir");
        assert_eq!(de(Tipo::Audio, &["C:/a.M4A"], con), "transcribir convertir");
        assert_eq!(de(Tipo::Audio, &["C:/a.opus"], con), "transcribir");
        assert_eq!(de(Tipo::Audio, &["C:/a.m4a", "C:/b.m4a"], con), "");
        assert_eq!(de(Tipo::Archivo, &["C:/a.docx"], con), "convertir");
        let foto = Elemento {
            rutas: vec!["C:/a.png".into()],
            miniatura: Some("m".into()),
            medidas: Some((9, 8)),
            ..elemento(Tipo::Archivo, "a.png")
        };
        assert_eq!(acciones(&foto, &HashSet::new()), [("texto", "Sacar texto"), ("fondo", "Quitar fondo")]);
        assert_eq!((fila(&foto, 0).texto, fila(&foto, 0).detalle), ("a.png".into(), "9 × 8, Ahora".into()));
        let enlace = |u: &str| acciones(&elemento(Tipo::Enlace, u), &HashSet::new());
        assert_eq!(enlace("https://a.com/a.jpg"), [("traer", "Traer imagen")]);
        assert_eq!(enlace("https://a.com/a.mp3"), [("traer", "Traer audio")]);
        assert_eq!(enlace("https://a.com/a"), []);
        assert_eq!(de(Tipo::Archivo, &["C:/a.exe"], con) + &de(Tipo::Archivo, &["C:/carpeta"], con), "");
        // Sin Filee no se ofrece convertir.
        assert_eq!(de(Tipo::Imagen, &[], &[]), "texto");
        assert_eq!(de(Tipo::Audio, &["C:/a.m4a"], &[]), "transcribir");
    }
}
