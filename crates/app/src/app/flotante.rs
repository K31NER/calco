//! El indicador y el marcador: lo que se ve mientras se graba, sin quitar el foco a nadie.

use std::{cell::Cell, rc::Rc, time::Duration};

use anyhow::Result;
use calco_nucleo::{Ajustes, captura::Lado};
use slint::{ComponentHandle, Timer};
use windows_sys::Win32::Foundation::HWND;

use super::{en_la_ventana, mover};
use crate::{
    sistema::{self, Area, Monitor, encajar},
    ui, ventana,
};

/// Entre el indicador y el borde de abajo, en puntos.
const MARGEN: f32 = 18.0;
/// Lo que se puede mover el ratón, en píxeles, y que siga siendo un clic.
const PULSO: i32 = 4;

/// Lo que enseñan mientras dura.
#[derive(Debug, Clone, Default)]
pub(super) struct Estado {
    pub fase: i32,
    pub reunion: bool,
    pub tiempo: String,
    pub nota: String,
    pub frase: String,
}

enum Cual {
    Indicador(ui::Indicador),
    Marcador(ui::Marcador, Lado),
}

pub(super) struct Flotante {
    cual: Cual,
    monitor: Monitor,
    /// Dónde ponerla en cuanto exista.
    donde: Cell<(i32, i32)>,
    /// Dónde estaban el cursor y la ventana al empezar a arrastrar.
    agarre: Cell<((i32, i32), (i32, i32))>,
    movida: Cell<bool>,
}

impl Drop for Flotante {
    fn drop(&mut self) {
        // Slint mantiene viva una ventana mientras se ve.
        let _ = match &self.cual {
            Cual::Indicador(v) => v.hide(),
            Cual::Marcador(v, _) => v.hide(),
        };
    }
}

impl Flotante {
    /// Abajo y en el centro del monitor donde está el cursor.
    pub(super) fn indicador(a: &Ajustes) -> Result<Rc<Flotante>> {
        let v = ventana::sin_activar(ui::Indicador::new)?;
        ventana::tenir(&v.global::<ui::Tema>(), a);
        let m = sistema::monitor_del_cursor();
        let (ancho, alto) = en_pixeles((v.get_ancho(), v.get_alto()), m.escala);
        let x = m.libre.izq + (m.libre.ancho() - ancho) / 2;
        let y = m.libre.aba - alto - (MARGEN * m.escala) as i32;
        Flotante::abrir(Cual::Indicador(v), m, (x, y))
    }

    /// Colgado del borde de arriba, donde se dejó la última vez.
    pub(super) fn marcador(a: &Ajustes, reunion: bool) -> Result<Rc<Flotante>> {
        let v = ventana::sin_activar(ui::Marcador::new)?;
        ventana::tenir(&v.global::<ui::Tema>(), a);
        let (lado, sitio) = (a.captura.lado, a.captura.sitio);
        // De esto depende su ancho.
        v.set_reunion(reunion);
        v.set_derecha(lado == Lado::Derecha);
        let m = sistema::monitor_del_cursor();
        let ancho = en_pixeles((v.get_ancho(), 0.0), m.escala).0;
        let donde = sitio_del_marcador(m.libre, ancho, lado, sitio);
        Flotante::abrir(Cual::Marcador(v, lado), m, donde)
    }

    /// El tema y el color, si cambian mientras se graba.
    pub(super) fn tenir(&self, a: &Ajustes) {
        match &self.cual {
            Cual::Indicador(v) => ventana::tenir(&v.global::<ui::Tema>(), a),
            Cual::Marcador(v, _) => ventana::tenir(&v.global::<ui::Tema>(), a),
        }
    }

    fn abrir(cual: Cual, monitor: Monitor, donde: (i32, i32)) -> Result<Rc<Flotante>> {
        let f = Rc::new(Flotante {
            cual,
            monitor,
            donde: Cell::new(donde),
            agarre: Cell::default(),
            movida: Cell::default(),
        });
        f.ventana().set_position(slint::PhysicalPosition::new(donde.0, donde.1));
        f.conectar();
        match &f.cual {
            Cual::Indicador(v) => v.show()?,
            Cual::Marcador(v, _) => v.show()?,
        }
        f.terminar(100);
        Ok(f)
    }

    fn ventana(&self) -> &slint::Window {
        match &self.cual {
            Cual::Indicador(v) => v.window(),
            Cual::Marcador(v, _) => v.window(),
        }
    }

    fn hwnd(&self) -> Option<HWND> {
        ventana::hwnd(self.ventana())
    }

    pub(super) fn es_marcador(&self) -> bool {
        matches!(self.cual, Cual::Marcador(..))
    }

    /// Lo que solo se puede hacer con la ventana ya creada: Slint la crea un poco después de pedirla.
    fn terminar(self: &Rc<Self>, intentos: u32) {
        if let Some(h) = self.hwnd() {
            ventana::sin_foco(h);
            ventana::vigilar(h, self.es_marcador());
            if !self.es_marcador() {
                ventana::enmarcar(h);
            }
            self.ajustar();
        } else if intentos > 0 {
            let debil = Rc::downgrade(self);
            Timer::single_shot(Duration::from_millis(5), move || {
                if let Some(f) = debil.upgrade() {
                    f.terminar(intentos - 1);
                }
            });
        }
    }

    /// La pone en su sitio con la medida que toca.
    fn ajustar(&self) {
        let Some(h) = self.hwnd() else { return };
        let e = self.monitor.escala;
        match &self.cual {
            Cual::Indicador(v) => mover(h, (self.donde.get(), en_pixeles((v.get_ancho(), v.get_alto()), e))),
            Cual::Marcador(v, lado) => {
                let medida = en_pixeles((v.get_ancho(), v.get_alto()), e);
                mover(h, (self.donde.get(), medida));
                let (ancho, alto) = en_pixeles((v.get_ancho_cinta(), v.get_alto_cinta()), e);
                let desde = if v.get_abierto() || *lado == Lado::Izquierda { 0 } else { medida.0 - ancho };
                let ancho = if v.get_abierto() { medida.0 } else { ancho };
                ventana::cinta(h, desde, (ancho, alto));
            }
        }
    }

    fn conectar(self: &Rc<Self>) {
        macro_rules! con {
            (|$f:ident| $e:expr) => {{
                let debil = Rc::downgrade(self);
                move || {
                    if let Some($f) = debil.upgrade() {
                        $e
                    }
                }
            }};
        }
        // Lo que puede cerrar la ventana va fuera de su propio aviso.
        match &self.cual {
            Cual::Indicador(v) => {
                v.on_agarrar(con!(|f| f.agarrar()));
                v.on_arrastrar(con!(|f| f.arrastrar()));
                v.on_ocultar(|| en_la_ventana(|app| app.mostrar_flotante(true)));
                v.on_pausar(|| en_la_ventana(|app| app.pausar_captura()));
                v.on_parar(|| en_la_ventana(|app| app.parar_captura()));
                v.on_abrir(|| en_la_ventana(|app| app.abrir_reunion()));
            }
            Cual::Marcador(v, _) => {
                v.on_cambio(con!(|f| f.ajustar()));
                v.on_agarrar(con!(|f| f.agarrar()));
                v.on_arrastrar(con!(|f| f.arrastrar()));
                v.on_soltar(con!(|f| f.soltar()));
                v.on_pausar(|| en_la_ventana(|app| app.pausar_captura()));
                v.on_parar(|| en_la_ventana(|app| app.parar_captura()));
            }
        }
    }

    fn agarrar(&self) {
        self.agarre.set((sistema::cursor(), self.donde.get()));
        self.movida.set(false);
    }

    fn arrastrar(&self) {
        let ((x0, y0), (izq, arr)) = self.agarre.get();
        let (x, y) = sistema::cursor();
        if !self.movida.get() && (x - x0).abs().max((y - y0).abs()) <= PULSO {
            return;
        }
        self.movida.set(true);
        self.donde.set(match &self.cual {
            Cual::Indicador(_) => (izq + x - x0, arr + y - y0),
            // Solo a lo ancho: sigue colgando de arriba.
            Cual::Marcador(v, _) => {
                let ancho = en_pixeles((v.get_ancho(), 0.0), self.monitor.escala).0;
                encajar((izq + x - x0, arr), (ancho, 0), self.monitor.libre)
            }
        });
        let Some(h) = self.hwnd() else { return };
        mover(h, (self.donde.get(), sistema::rectangulo(h).1));
    }

    /// Un clic devuelve el indicador; si se arrastró, se recuerda dónde.
    fn soltar(&self) {
        let Cual::Marcador(v, _) = &self.cual else { return };
        if !self.movida.get() {
            return en_la_ventana(|app| app.mostrar_flotante(false));
        }
        let a = self.monitor.libre;
        let hueco = a.ancho() - en_pixeles((v.get_ancho(), 0.0), self.monitor.escala).0;
        let sitio = (self.donde.get().0 - a.izq) as f32 / hueco.max(1) as f32;
        en_la_ventana(move |app| app.recordar_marcador(sitio.clamp(0.0, 1.0)));
    }

    pub(super) fn poner(&self, e: &Estado) {
        match &self.cual {
            Cual::Indicador(v) => {
                v.set_fase(e.fase);
                v.set_reunion(e.reunion);
                v.set_tiempo((&e.tiempo).into());
                v.set_nota((&e.nota).into());
                v.set_frase((&e.frase).into());
            }
            Cual::Marcador(v, _) => {
                v.set_fase(e.fase);
                v.set_tiempo((&e.tiempo).into());
            }
        }
    }

    /// Dice cómo acabó. Crece hacia arriba si hace falta.
    pub(super) fn avisar(&self, t: &str, bien: bool, con_abrir: bool) {
        let Cual::Indicador(v) = &self.cual else { return };
        let antes = v.get_alto();
        v.set_bien(bien);
        v.set_con_abrir(con_abrir);
        v.set_aviso(t.into());
        let (x, y) = self.donde.get();
        let e = self.monitor.escala;
        self.donde.set((x, y + en_pixeles((0.0, antes), e).1 - en_pixeles((0.0, v.get_alto()), e).1));
        self.ajustar();
    }
}

fn en_pixeles((ancho, alto): (f32, f32), escala: f32) -> (i32, i32) {
    ((ancho * escala).round() as i32, (alto * escala).round() as i32)
}

/// Pegado al borde de arriba. `sitio` va de 0 a 1 en lo que se puede correr.
fn sitio_del_marcador(a: Area, ancho: i32, lado: Lado, sitio: Option<f32>) -> (i32, i32) {
    // Sin llegar a la esquina, donde están el menú o el botón de cerrar de otras ventanas.
    const APARTE: f32 = 0.05;
    let sitio = sitio.unwrap_or(if lado == Lado::Derecha { 1.0 - APARTE } else { APARTE });
    let x = a.izq + ((a.ancho() - ancho) as f32 * sitio).round() as i32;
    encajar((x, a.arr), (ancho, 0), a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_marcador_cuelga_de_arriba() {
        let a = Area { izq: 0, arr: 0, der: 1920, aba: 1040 };
        let en = |lado, sitio| sitio_del_marcador(a, 220, lado, sitio);
        assert_eq!((en(Lado::Izquierda, None), en(Lado::Derecha, None)), ((85, 0), (1615, 0)));
        assert_eq!(en(Lado::Izquierda, Some(0.5)), (850, 0));
        // Uno imposible se mete dentro.
        assert_eq!((en(Lado::Derecha, Some(9.0)), en(Lado::Derecha, Some(-3.0))), ((1700, 0), (0, 0)));
        // Un monitor a la izquierda del principal y más alto.
        let a = Area { izq: -2560, arr: -200, der: 0, aba: 1200 };
        assert_eq!(sitio_del_marcador(a, 220, Lado::Derecha, Some(1.0)), (-220, -200));
        assert_eq!(sitio_del_marcador(a, 220, Lado::Izquierda, Some(0.0)), (-2560, -200));
    }
}
