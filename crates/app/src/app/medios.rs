//! Ver y oír lo copiado: la imagen en su ventana, el audio aquí mismo.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::Duration,
};

use anyhow::{Context, Result};
use calco_nucleo::ia::{Peticion, Respuesta};
use slint::ComponentHandle;

use super::{App, en_la_ventana, visor::Visor};
use crate::{
    ia::Ia,
    ui::{Acciones, Sonido},
    ventana,
};

pub(super) struct Medios {
    /// Otro `calco-ia`, para poder transcribir un audio mientras suena.
    altavoz: Ia,
    turno: Cell<u64>,
    visor: RefCell<Option<Rc<Visor>>>,
}

impl Medios {
    pub(super) fn nuevos(abrir: impl Fn() -> Command + Send + 'static) -> Result<Medios> {
        let altavoz = Ia::nueva(abrir, Duration::from_secs(5), |n, r| en_la_ventana(move |app| app.suena(n, r)))?;
        Ok(Medios { altavoz, turno: Cell::default(), visor: RefCell::default() })
    }
}

impl App {
    pub(super) fn conectar_medios(self: &Rc<Self>) {
        let a = self.ui.global::<Acciones>();
        let app = self.clone();
        a.on_ver(move |id| app.ver(id.into()));
        let app = self.clone();
        a.on_sonar(move |id| app.sonar(id));
        let app = self.clone();
        a.on_saltar(move |id, a| app.reproducir(id, a));
    }

    fn ver(&self, id: i64) {
        let hecho = (|| {
            let e = self.historial.borrow().elemento(id)?.context("ese elemento ya no está")?;
            let ruta = e
                .imagen
                .or_else(|| e.miniatura.and(e.rutas.into_iter().next()))
                .context("ese elemento no es una imagen")?;
            let cerca = ventana::hwnd(self.ui.window()).context("Calco no está abierto")?;
            Visor::abrir(&ruta, self.ui.global::<crate::ui::Tema>().get_oscuro(), cerca)
        })();
        match hecho {
            Ok(v) => {
                self.medios.visor.replace(Some(v));
                self.cerrar();
            }
            Err(e) => self.contar(format!("{e:#}")),
        }
    }

    pub(super) fn cerrar_visor(&self) {
        self.medios.visor.take();
    }

    /// El botón del audio: lo hace sonar, lo para o sigue por donde iba.
    fn sonar(&self, id: i32) {
        let s = self.ui.global::<Sonido>();
        if s.get_id() != id {
            self.reproducir(id, 0.0);
        } else if s.get_sonando() {
            self.medios.altavoz.cancelar(self.medios.turno.get());
            s.set_sonando(false);
        } else {
            self.reproducir(id, s.get_avance());
        }
    }

    fn reproducir(&self, id: i32, desde: f32) {
        let ruta = self.historial.borrow().elemento(id.into()).map(|e| e.and_then(|e| e.rutas.into_iter().next()));
        let ruta: PathBuf = match ruta.and_then(|r| r.context("ese audio ya no está")) {
            Ok(r) => r,
            Err(e) => return self.contar(format!("{e:#}")),
        };
        self.callar();
        let n = self.medios.turno.get() + 1;
        self.medios.turno.set(n);
        let s = self.ui.global::<Sonido>();
        s.set_id(id);
        s.set_avance(desde);
        s.set_sonando(true);
        self.medios.altavoz.pedir(n, Peticion::Reproducir { ruta, desde }, Vec::new());
    }

    /// Para lo que esté sonando y olvida por dónde iba.
    pub(super) fn callar(&self) {
        let s = self.ui.global::<Sonido>();
        if s.get_sonando() {
            self.medios.altavoz.cancelar(self.medios.turno.get());
        }
        s.set_sonando(false);
        s.set_avance(0.0);
        s.set_id(0);
    }

    fn suena(&self, n: u64, r: Respuesta) {
        let s = self.ui.global::<Sonido>();
        // Lo de antes de pararlo ya no interesa.
        if n != self.medios.turno.get() || !s.get_sonando() {
            return;
        }
        match r {
            Respuesta::Avance(a) => return s.set_avance(a),
            Respuesta::Fallo(e) => self.contar(e),
            Respuesta::Hecho | Respuesta::Texto(_) | Respuesta::Traducido { .. } => {}
        }
        s.set_sonando(false);
        s.set_avance(0.0);
        s.set_id(0);
    }
}
