//! Calco entero: une el historial, la ventana, el atajo y el portapapeles.
//!
//! Todo ocurre en el hilo de la ventana. Los demás hilos (portapapeles, atajo, bandeja)
//! solo mandan avisos con [`en_la_ventana`].

mod ayudas;
pub(crate) mod captura;
mod carpetas;
mod flotante;
mod medios;
mod visor;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use calco_nucleo::{
    Ajustes, Apertura, Atajo, Elemento, Guardados, Historial, Miniatura, Nuevo, limpiar, limpiar_ahora, miniatura,
};
use slint::{
    ComponentHandle, Timer, TimerMode,
    winit_030::{EventResult, WinitWindowAccessor, winit::event::WindowEvent},
};
use windows_sys::{
    Win32::Foundation::HWND,
    Win32::UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos},
    },
    w,
};

use crate::{
    atajo::{self, Vigia},
    bandeja::{self, Orden},
    pegar::{self, Destino, Resultado},
    portapapeles::{self, Escucha},
    sistema,
    ui::{Acciones, Opciones, Principal},
    ventana::{self, Vista},
};

/// Cuántos elementos enseña la lista. Para lo demás está el buscador.
const LIMITE: usize = 200;
const HORA: Duration = Duration::from_secs(60 * 60);

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// Ejecuta algo en el hilo de la ventana. Vuelve enseguida.
pub fn en_la_ventana(f: impl FnOnce(&Rc<App>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(app) = APP.with_borrow(Clone::clone) {
            f(&app);
        }
    });
}

/// Windows se apaga: al volver de aquí se acaba Calco.
pub(crate) fn apagar() {
    if let Some(app) = APP.with_borrow(Clone::clone) {
        app.acabar_captura(Duration::from_secs(3));
    }
}

/// Lleva al historial algo nuevo. La miniatura se hace en otro hilo, para no parar la ventana.
fn recibir(n: Result<Nuevo>, elegir: bool) {
    let hacer = move || {
        let listo = n.and_then(|n| {
            // Un servidor apagado haría esperar mucho.
            let lejos = matches!(&n, Nuevo::Archivos(r) if r.iter().any(|r| ventana::de_red(r)));
            Ok((if lejos { None } else { miniatura(&n)? }, n))
        });
        en_la_ventana(move |app| match listo {
            Ok((mini, n)) => app.agregar(n, mini, elegir),
            Err(e) => app.contar(format!("No se guardó lo último que copiaste: {e:#}")),
        });
    };
    if elegir {
        thread::spawn(hacer);
    } else {
        // Lo copiado ya llega desde el hilo que escucha.
        hacer();
    }
}

pub struct App {
    ui: Principal,
    vista: Vista,
    carpeta: PathBuf,
    con_windows: bool,
    historial: RefCell<Historial>,
    ajustes: RefCell<Ajustes>,
    guardados: RefCell<Guardados>,
    /// La carpeta abierta en Guardados.
    abierta: Cell<Option<u32>>,
    pendiente_hoja: RefCell<carpetas::Pendiente>,
    ayudas: ayudas::Ayudas,
    medios: medios::Medios,
    captura: captura::Captura,
    vigia: RefCell<Option<Vigia>>,
    escucha: RefCell<Option<Escucha>>,
    destino: Cell<Destino>,
    visible: Cell<bool>,
    /// Ya ha tenido el foco desde que se abrió: si lo pierde, se cierra.
    con_foco: Cell<bool>,
    /// Lo que hay que contar la próxima vez que se abra.
    pendiente: RefCell<Option<String>>,
}

/// Dónde guarda Calco cada cosa.
pub struct Lugares {
    pub datos: PathBuf,
    pub modelos: PathBuf,
    /// Lo que se convierte.
    pub convertidos: PathBuf,
    /// Falso al probar: no se toca lo que arranca con Windows.
    pub con_windows: bool,
}

/// Arranca Calco y no vuelve hasta que se cierra.
pub fn correr(lugares: Lugares) -> Result<()> {
    let (carpeta, con_windows) = (lugares.datos, lugares.con_windows);
    let (historial, apertura) = Historial::abrir(&carpeta)?;
    let (ajustes, apertura_ajustes) = Ajustes::leer(&carpeta)?;
    let (guardados, apertura_guardados) = Guardados::abrir(&carpeta)?;
    ventana::preparar_slint()?;
    let ui = Principal::new()?;
    sistema::quitar_entrada_directa();
    let vista = Vista::nueva(&ui);
    vista.poner_ajustes(&ajustes);
    let medios = medios::Medios::nuevos(ayudas::programa(&lugares.modelos)?)?;
    let ayudas = ayudas::Ayudas::nuevas(lugares.modelos, lugares.convertidos, ajustes.reposo)?;
    let app = Rc::new(App {
        ui,
        vista,
        carpeta,
        con_windows,
        historial: RefCell::new(historial),
        ajustes: RefCell::new(ajustes),
        guardados: RefCell::new(guardados),
        abierta: Cell::default(),
        pendiente_hoja: RefCell::default(),
        ayudas,
        medios,
        captura: captura::Captura::default(),
        vigia: RefCell::default(),
        escucha: RefCell::default(),
        destino: Cell::default(),
        visible: Cell::default(),
        con_foco: Cell::default(),
        pendiente: RefCell::default(),
    });
    if let Apertura::Recuperada { apartada } = apertura {
        let nombre = apartada.file_name().unwrap_or_default().to_string_lossy().into_owned();
        app.contar(format!("El historial estaba dañado y se empezó uno nuevo. El anterior sigue en {nombre}"));
    }
    if let Apertura::Recuperada { apartada } = apertura_ajustes {
        let nombre = apartada.file_name().unwrap_or_default().to_string_lossy().into_owned();
        app.contar(format!("Los ajustes estaban dañados: revísalos. Los anteriores siguen en {nombre}"));
    }
    if let Apertura::Recuperada { apartada } = apertura_guardados {
        let nombre = apartada.file_name().unwrap_or_default().to_string_lossy().into_owned();
        app.contar(format!("Los guardados estaban dañados: volvió la última copia. El archivo sigue en {nombre}"));
    }
    app.conectar();
    app.conectar_carpetas();
    app.conectar_ayudas();
    app.conectar_medios();
    app.conectar_captura();
    let _frente = pegar::recordar_frente();
    APP.set(Some(app.clone()));

    app.limpiar();
    let cada_hora = Timer::default();
    let a = app.clone();
    cada_hora.start(TimerMode::Repeated, HORA, move || a.limpiar());
    app.registrar(true);
    app.poner_arranque(false);
    let _icono = bandeja::poner(|orden| en_la_ventana(move |app| app.ordenar(orden)))?;
    let elegido = app.ajustes.borrow().atajo;
    match elegido {
        Some(a) => {
            if let Err(e) = app.poner_atajo(a) {
                app.contar(format!("{e:#}"));
            }
        }
        // La primera vez se pregunta.
        None => en_la_ventana(|app| app.abrir()),
    }
    slint::run_event_loop_until_quit()?;
    // Suelta los hilos y la base de datos antes de salir.
    app.vigia.take();
    app.escucha.take();
    app.ayudas.cancelar();
    app.callar();
    app.cerrar_visor();
    // Terminar puede tardar: que no se quede nada a la vista.
    app.soltar_flotante();
    let _ = app.ui.hide();
    app.acabar_captura(Duration::from_secs(5));
    APP.take();
    Ok(())
}

impl App {
    fn conectar(self: &Rc<Self>) {
        let ui = &self.ui;
        // Cada acción recibe su propia referencia a la app.
        macro_rules! con {
            (|$app:ident $(, $p:ident)*| $e:expr) => {{
                let $app = self.clone();
                move |$($p),*| $e
            }};
        }
        let acciones = ui.global::<Acciones>();
        acciones.on_pegar(con!(|app, id| app.pegar(id.into())));
        acciones.on_fijar(con!(|app, id| app.fijar(id.into())));
        acciones.on_borrar(con!(|app, id| app.intentar(|a| a.historial.borrow_mut().borrar(id.into()))));
        let opciones = ui.global::<Opciones>();
        opciones.on_cambiar(con!(|app, clave, valor| app.cambiar(&clave, &valor)));
        opciones.on_idiomas(con!(|app, todos| app.idiomas(todos)));
        opciones.on_limpiar(con!(|app| app.limpiar_ahora()));
        opciones.on_abrir_windows(|| abrir_direccion(w!("ms-settings:clipboard")));
        opciones.on_descargar_filee(|| abrir_direccion(w!("https://github.com/KnifeLemon/Filee/releases/latest")));
        ui.on_buscar(con!(|app, _texto| {
            if app.ui.get_pestana() == 1 {
                app.ui.global::<crate::ui::Guardados>().set_elegido(0);
                app.refrescar_carpetas();
                app.ui.invoke_al_principio();
                return;
            }
            app.ui.set_elegido(0);
            app.refrescar();
            app.ui.invoke_mostrar_elegido();
        }));
        ui.on_cambio_seccion(con!(|app| {
            // Cada sección busca en lo suyo.
            app.ui.set_busca("".into());
            app.refrescar();
            app.refrescar_carpetas();
        }));
        ui.on_cerrar(con!(|app| app.cerrar()));
        ui.window().on_winit_window_event(con!(|app, _ventana, evento| {
            match evento {
                WindowEvent::Focused(true) => app.con_foco.set(true),
                WindowEvent::Focused(false) if app.visible.get() && app.con_foco.get() => {
                    // Fuera de este aviso: aquí la ventana aún se está dibujando.
                    en_la_ventana(|app| app.cerrar());
                }
                _ => {}
            }
            EventResult::Propagate
        }));
    }

    fn ordenar(self: &Rc<Self>, orden: Orden) {
        match orden {
            Orden::Abrir => self.abrir(),
            Orden::Pausar => {
                let pausado = self.escucha.borrow().is_none();
                self.registrar(pausado);
            }
            Orden::Acerca => {
                if !self.visible.get() {
                    self.abrir();
                }
                self.ui.global::<Opciones>().set_acerca(true);
            }
            Orden::Salir => self.salir(),
        }
    }

    pub fn salir(&self) {
        let _ = slint::quit_event_loop();
    }

    /// Registra, o deja de registrar, lo que se copia.
    fn registrar(&self, si: bool) {
        self.escucha.take();
        if si {
            match portapapeles::escuchar(|n| recibir(n, false)) {
                Ok(e) => *self.escucha.borrow_mut() = Some(e),
                Err(e) => self.contar(format!("{e:#}")),
            }
        }
    }

    fn agregar(&self, n: Nuevo, mini: Option<Miniatura>, elegir: bool) {
        self.intentar(|a| {
            let id = a.historial.borrow_mut().agregar_con(n, mini, sistema::ahora())?;
            if let (true, true, Some(id)) = (elegir, a.visible.get(), id) {
                a.refrescar();
                a.vista.elegir(id);
                a.ui.invoke_mostrar_elegido();
            }
            Ok(())
        });
    }

    /// Hace algo con el historial, enseña cómo queda y, si falla, lo cuenta.
    fn intentar(&self, f: impl FnOnce(&App) -> Result<()>) {
        if let Err(e) = f(self) {
            self.contar(format!("{e:#}"));
        }
        if self.visible.get() {
            self.refrescar();
        }
    }

    fn refrescar(&self) {
        match self.historial.borrow().lista(&self.ui.get_busca(), LIMITE) {
            Ok(l) => self.vista.poner(l, sistema::ahora()),
            Err(e) => self.contar(format!("{e:#}")),
        }
    }

    /// Enseña un aviso ahora o, si la ventana está cerrada, al abrirla.
    fn contar(&self, t: String) {
        if self.visible.get() {
            self.ui.invoke_avisar(t.into());
        } else {
            let mut p = self.pendiente.borrow_mut();
            match &mut *p {
                Some(ya) if ya.contains(&t) => {}
                Some(ya) => *ya = format!("{ya}\n{t}"),
                None => *p = Some(t),
            }
        }
    }

    /// Abre la ventana junto al cursor; si ya estaba abierta, la cierra.
    pub fn abrir(self: &Rc<Self>) {
        if self.visible.get() {
            return self.cerrar();
        }
        self.destino.set(pegar::frente());
        self.buscar_filee();
        self.con_foco.set(false);
        self.ui.set_busca("".into());
        self.refrescar();
        self.refrescar_carpetas();
        let ajustes = self.ajustes.borrow().clone();
        let donde = sistema::sitio(ajustes.tamano);
        let (x, y) = donde.0;
        self.ui.window().set_position(slint::PhysicalPosition::new(x, y));
        if let Err(e) = self.ui.show() {
            eprintln!("calco: no se pudo abrir la ventana: {e}");
            return;
        }
        self.visible.set(true);
        // Por si el tema de Windows cambió mientras estaba cerrada.
        self.vista.poner_ajustes(&ajustes);
        self.vista.vestir(&ajustes);
        self.ui.invoke_preparar();
        self.ui.set_preguntar(ajustes.atajo.is_none());
        if let Some(t) = self.pendiente.take() {
            self.ui.invoke_avisar(t.into());
        }
        if let Some(h) = ventana::hwnd(self.ui.window()) {
            // Al pasar a un monitor con otra escala, Windows puede haberla movido.
            mover(h, donde);
            pegar::ganar_permiso();
            if !pegar::poner_delante(h) {
                pegar::ganar_permiso();
                pegar::poner_delante(h);
            }
        }
    }

    fn cerrar(&self) {
        if self.visible.replace(false) {
            self.dejar_ayuda();
            self.callar();
            let _ = self.ui.hide();
        }
    }

    fn pegar(&self, id: i64) {
        let e = self.historial.borrow().elemento(id).and_then(|e| e.context("ese elemento ya no está"));
        match e {
            Ok(e) => self.pegar_elemento(&e),
            Err(e) => self.contar(format!("{e:#}")),
        }
    }

    fn pegar_elemento(&self, e: &Elemento) {
        if let Err(e) = portapapeles::escribir(e) {
            return self.contar(format!("{e:#}"));
        }
        // Al ceder el foco, la ventana no debe cerrarse sola: si no se pudo pegar, avisa.
        self.con_foco.set(false);
        match pegar::pegar_en(self.destino.get()) {
            Resultado::Pegado => self.cerrar(),
            Resultado::SoloCopiado => {
                self.con_foco.set(true);
                self.contar("Copiado. Aquí Windows no deja pegar a Calco: usa Ctrl + V".into());
            }
        }
    }

    fn fijar(&self, id: i64) {
        self.intentar(|a| {
            let fijado = a.historial.borrow().elemento(id)?.is_some_and(|e| e.fijado);
            a.historial.borrow_mut().fijar(id, !fijado)
        });
        // Al fijarlo cambia de sitio: sigue siendo el elegido.
        self.vista.elegir(id);
        self.ui.invoke_mostrar_elegido();
    }

    fn cambiar(&self, clave: &str, valor: &str) {
        let mut nuevos = self.ajustes.borrow().clone();
        if !ventana::cambiar(&mut nuevos, clave, valor) {
            return;
        }
        if clave == "atajo"
            && let Some(a) = nuevos.atajo
            && let Err(e) = self.poner_atajo(a)
        {
            self.ui.set_preguntar(self.ajustes.borrow().atajo.is_none());
            return self.contar(format!("{e:#}"));
        }
        self.ajustes.replace(nuevos.clone());
        self.guardar_ajustes();
        self.vista.poner_ajustes(&nuevos);
        self.vista.vestir(&nuevos);
        self.ayudas.reposar(nuevos.reposo);
        self.tenir_flotante();
        if clave.starts_with("captura-") {
            self.poner_nombre_libre();
        }
        if clave == "arranque" {
            self.poner_arranque(true);
        }
        if clave == "tamano"
            && let Some(h) = ventana::hwnd(self.ui.window())
        {
            mover(h, sistema::sitio_al_crecer(h, nuevos.tamano));
        }
    }

    fn idiomas(&self, todos: bool) -> slint::ModelRc<crate::ui::Opcion> {
        let v = ventana::idiomas(&self.ajustes.borrow(), self.ayudas.modelos(), todos);
        slint::ModelRc::new(slint::VecModel::from(v))
    }

    /// Cambia el atajo. Si el nuevo falla, deja puesto el que había.
    fn poner_atajo(&self, a: Atajo) -> Result<()> {
        let avisar = || en_la_ventana(|app| app.abrir());
        let nuevo = atajo::vigilar(a, avisar)?;
        *self.vigia.borrow_mut() = Some(nuevo);
        Ok(())
    }

    /// Al empezar también, por si Calco cambió de carpeta.
    fn poner_arranque(&self, a_mano: bool) {
        if self.con_windows
            && let Err(e) = sistema::arrancar_con_windows(self.ajustes.borrow().arranque.unwrap_or(true), a_mano)
        {
            self.contar(format!("{e:#}"));
        }
    }

    fn guardar_ajustes(&self) {
        if let Err(e) = self.ajustes.borrow().guardar(&self.carpeta) {
            self.contar(format!("{e:#}"));
        }
    }

    /// Al arrancar y cada hora.
    fn limpiar(&self) {
        self.intentar(|a| {
            let mut ajustes = a.ajustes.borrow().clone();
            let hecho = limpiar(&mut a.historial.borrow_mut(), &mut ajustes, sistema::ahora(), sistema::sesion());
            if hecho.is_ok() && ajustes != a.ajustes.replace(ajustes.clone()) {
                a.guardar_ajustes();
            }
            hecho.map(drop)
        });
        if let Err(e) = self.guardados.borrow().copia_del_dia(sistema::ahora()) {
            self.contar(format!("{e:#}"));
        }
    }

    fn limpiar_ahora(&self) {
        let hecho = limpiar_ahora(&mut self.historial.borrow_mut(), &self.ajustes.borrow(), sistema::ahora());
        self.refrescar();
        self.contar(match hecho {
            Ok(0) => "No había nada que limpiar".into(),
            Ok(1) => "Se borró 1 elemento".into(),
            Ok(n) => format!("Se borraron {n} elementos"),
            Err(e) => format!("{e:#}"),
        });
    }
}

fn abrir_direccion(d: *const u16) {
    let nada = std::ptr::null();
    unsafe { ShellExecuteW(std::ptr::null_mut(), w!("open"), d, nada, nada, SW_SHOWNORMAL) };
}

fn mover(h: HWND, ((x, y), (ancho, alto)): ((i32, i32), (i32, i32))) {
    unsafe { SetWindowPos(h, std::ptr::null_mut(), x, y, ancho, alto, SWP_NOZORDER | SWP_NOACTIVATE) };
}
