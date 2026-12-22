//! La pestaña Guardados: qué carpeta está abierta y qué se está escribiendo.

use std::rc::Rc;

use anyhow::{Context, Result};
use calco_nucleo::{Elemento, Tipo};
use slint::ComponentHandle;

use super::App;
use crate::{
    estante,
    ui::{Acciones, Guardados as Panel},
};

const CARPETA: i32 = 1;
const TEXTO: i32 = 2;
const DESTINO: i32 = 3;
const BORRAR: i32 = 4;

/// Lo que se hará al aceptar la hoja abierta.
#[derive(Debug, Clone, Default)]
pub(super) enum Pendiente {
    #[default]
    Nada,
    CrearCarpeta(Option<u32>),
    EditarCarpeta(u32),
    CrearTexto(u32),
    EditarTexto(u32),
    Mover(u32),
    /// Guardar algo de Copiado en la carpeta que se elija.
    Guardar(String),
    /// Todavía no hay carpetas: al crear la primera, se guarda ahí.
    CrearCarpetaYGuardar(String),
    BorrarCarpeta(u32),
    BorrarTexto(u32),
}

impl App {
    fn panel(&self) -> Panel<'_> {
        self.ui.global::<Panel>()
    }

    pub(super) fn conectar_carpetas(self: &Rc<Self>) {
        estante::preparar(&self.ui);
        macro_rules! con {
            (|$app:ident $(, $p:ident)*| $e:expr) => {{
                let $app = self.clone();
                move |$($p),*| $e
            }};
        }
        let p = self.panel();
        p.on_abrir(con!(|app, id| app.ir_a(Some(id as u32))));
        p.on_atras(con!(|app| app.subir()));
        p.on_pegar(con!(|app, id| app.pegar_guardado(id as u32)));
        p.on_carpeta_nueva(con!(|app| app.pedir_carpeta(Pendiente::CrearCarpeta(app.abierta.get()))));
        p.on_texto_nuevo(con!(|app| if let Some(c) = app.abierta.get() {
            app.pedir_texto("Texto nuevo", "", "", Pendiente::CrearTexto(c));
        }));
        p.on_editar(con!(|app, carpeta, id| app.editar(carpeta, id as u32)));
        p.on_mover(con!(|app, id| app.pedir_destino("Mover a…", Pendiente::Mover(id as u32))));
        p.on_borrar(con!(|app, carpeta, id| app.pedir_borrar(carpeta, id as u32)));
        p.on_aceptar(con!(|app| app.aceptar(None)));
        p.on_elegir_destino(con!(|app, id| app.aceptar(Some(id as u32))));
        self.ui.global::<Acciones>().on_guardar(con!(|app, id| app.guardar_copiado(id.into())));
    }

    pub(super) fn refrescar_carpetas(&self) {
        let g = self.guardados.borrow();
        if self.abierta.get().is_some_and(|id| g.carpeta(id).is_none()) {
            self.abierta.set(None);
        }
        estante::poner(&self.ui, &g, self.abierta.get(), &self.ui.get_busca());
    }

    pub(super) fn ir_a(&self, carpeta: Option<u32>) {
        self.abierta.set(carpeta);
        self.ui.set_busca("".into());
        self.panel().set_elegido(0);
        self.refrescar_carpetas();
        self.ui.invoke_al_principio();
    }

    /// A la carpeta de arriba, con la que se deja elegida.
    fn subir(&self) {
        let Some(id) = self.abierta.get() else { return };
        let (madre, sitio) = {
            let g = self.guardados.borrow();
            let madre = g.madre(id);
            let hermanas = madre.and_then(|m| g.carpeta(m)).map_or(g.raiz(), |c| &c.carpetas);
            (madre, hermanas.iter().position(|c| c.id == id))
        };
        self.ir_a(madre);
        self.panel().set_elegido(sitio.unwrap_or(0) as i32);
    }

    fn pegar_guardado(&self, id: u32) {
        let contenido = self.guardados.borrow().texto(id).map(|(t, _)| t.contenido.clone());
        match contenido {
            Some(t) => self.pegar_elemento(&suelto(t)),
            None => self.contar("Ese texto ya no está".into()),
        }
    }

    fn guardar_copiado(&self, id: i64) {
        match self.historial.borrow().elemento(id).and_then(|e| e.context("ese elemento ya no está")) {
            Ok(e) => self.guardar_texto(e.texto),
            Err(e) => self.contar(format!("{e:#}")),
        }
    }

    /// Pregunta en qué carpeta dejar un texto.
    pub(super) fn guardar_texto(&self, t: String) {
        self.ui.set_pestana(1);
        self.ir_a(None);
        if self.guardados.borrow().raiz().is_empty() {
            self.pedir_carpeta(Pendiente::CrearCarpetaYGuardar(t));
        } else {
            self.pedir_destino("Guardar en…", Pendiente::Guardar(t));
        }
    }

    fn pedir_carpeta(&self, que: Pendiente) {
        let p = self.panel();
        let editada = match que {
            Pendiente::EditarCarpeta(id) => self.guardados.borrow().carpeta(id).cloned(),
            _ => None,
        };
        p.set_titulo(match &que {
            Pendiente::EditarCarpeta(_) => "Editar carpeta".into(),
            Pendiente::CrearCarpetaYGuardar(_) => "Crea tu primera carpeta".into(),
            _ => "Carpeta nueva".into(),
        });
        p.set_nombre(editada.as_ref().map(|c| (&c.nombre).into()).unwrap_or_default());
        p.set_color(editada.as_ref().map_or(3, |c| i32::from(c.color)));
        p.set_icono(editada.as_ref().map_or("folder".into(), |c| (&c.icono).into()));
        self.pendiente_hoja.replace(que);
        p.set_hoja(CARPETA);
    }

    fn pedir_texto(&self, titulo: &str, nombre: &str, contenido: &str, que: Pendiente) {
        let p = self.panel();
        p.set_titulo(titulo.into());
        p.set_nombre(nombre.into());
        p.set_contenido(contenido.into());
        self.pendiente_hoja.replace(que);
        p.set_hoja(TEXTO);
    }

    fn pedir_destino(&self, titulo: &str, que: Pendiente) {
        let g = self.guardados.borrow();
        let menos = if let Pendiente::Mover(t) = que { g.texto(t).map(|t| t.1) } else { None };
        estante::poner_destinos(&self.ui, &g, menos);
        let p = self.panel();
        if slint::Model::row_count(&p.get_destinos()) == 0 {
            return self.contar("No hay otra carpeta a la que moverlo".into());
        }
        p.set_titulo(titulo.into());
        self.pendiente_hoja.replace(que);
        p.set_hoja(DESTINO);
    }

    fn editar(&self, carpeta: bool, id: u32) {
        if carpeta {
            return self.pedir_carpeta(Pendiente::EditarCarpeta(id));
        }
        let t = self.guardados.borrow().texto(id).map(|(t, _)| t.clone());
        if let Some(t) = t {
            self.pedir_texto("Editar texto", &t.titulo, &t.contenido, Pendiente::EditarTexto(id));
        }
    }

    fn pedir_borrar(&self, carpeta: bool, id: u32) {
        let g = self.guardados.borrow();
        let (nombre, pregunta, que) = if carpeta {
            let Some(c) = g.carpeta(id) else { return };
            let pregunta = match g.cuantos(id) {
                0 => "Está vacía.".into(),
                1 => "Se borrará también el texto que contiene.".into(),
                n => format!("Se borrarán también los {n} textos que contiene."),
            };
            (c.nombre.clone(), pregunta, Pendiente::BorrarCarpeta(id))
        } else {
            let Some((t, _)) = g.texto(id) else { return };
            (t.nombre().chars().take(60).collect(), "No se puede deshacer.".into(), Pendiente::BorrarTexto(id))
        };
        let p = self.panel();
        p.set_titulo(format!("¿Borrar «{nombre}»?").into());
        p.set_pregunta(pregunta.into());
        self.pendiente_hoja.replace(que);
        p.set_hoja(BORRAR);
    }

    /// Hace lo que estaba pendiente. Si falla, la hoja sigue abierta con lo escrito.
    fn aceptar(&self, destino: Option<u32>) {
        let p = self.panel();
        let que = self.pendiente_hoja.borrow().clone();
        let (nombre, contenido, icono) = (p.get_nombre(), p.get_contenido(), p.get_icono());
        let color = p.get_color() as u8;
        let hecho = (|| -> Result<Option<&str>> {
            let mut g = self.guardados.borrow_mut();
            Ok(match que {
                Pendiente::Nada => None,
                Pendiente::CrearCarpeta(madre) => {
                    g.crear_carpeta(madre, &nombre, color, &icono)?;
                    None
                }
                Pendiente::EditarCarpeta(id) => {
                    g.editar_carpeta(id, &nombre, color, &icono)?;
                    None
                }
                Pendiente::CrearCarpetaYGuardar(t) => {
                    let c = g.crear_carpeta(None, &nombre, color, &icono)?;
                    g.poner_texto(c, "", &t)?;
                    Some("Guardado")
                }
                Pendiente::CrearTexto(c) => {
                    g.poner_texto(c, &nombre, &contenido)?;
                    None
                }
                Pendiente::EditarTexto(id) => {
                    g.editar_texto(id, &nombre, &contenido)?;
                    None
                }
                Pendiente::Mover(id) => {
                    g.mover_texto(id, destino.context("elige una carpeta")?)?;
                    Some("Movido")
                }
                Pendiente::Guardar(t) => {
                    g.poner_texto(destino.context("elige una carpeta")?, "", &t)?;
                    Some("Guardado")
                }
                Pendiente::BorrarCarpeta(id) => {
                    g.borrar_carpeta(id)?;
                    None
                }
                Pendiente::BorrarTexto(id) => {
                    g.borrar_texto(id)?;
                    None
                }
            })
        })();
        match hecho {
            Ok(aviso) => {
                self.pendiente_hoja.take();
                p.set_hoja(0);
                self.refrescar_carpetas();
                if let Some(t) = aviso {
                    self.contar(t.into());
                }
            }
            Err(e) => self.contar(format!("{e:#}")),
        }
    }
}

/// Un texto que no está en el historial, listo para pegar.
pub(super) fn suelto(texto: String) -> Elemento {
    Elemento {
        id: 0,
        tipo: Tipo::Texto,
        texto,
        html: None,
        imagen: None,
        miniatura: None,
        medidas: None,
        rutas: Vec::new(),
        fijado: false,
        copiado: 0,
    }
}
