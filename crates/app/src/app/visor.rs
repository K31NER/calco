//! La ventana donde se ve una imagen en grande.

use std::{cell::Cell, path::Path, rc::Rc, time::Duration};

use anyhow::{Context, Result};
use calco_nucleo::Ajustes;
use image::{DynamicImage, imageops::FilterType};
use slint::{ComponentHandle, PhysicalSize, Rgba8Pixel, SharedPixelBuffer};
use windows_sys::Win32::Foundation::HWND;

use super::{en_la_ventana, mover};
use crate::{
    pegar,
    sistema::{self, Area},
    ui, ventana,
};

/// Lo que ocupa como mucho la ventana, de la parte libre del monitor.
const PARTE: f32 = 0.7;
/// Para que siempre quepan los botones, en puntos.
const MINIMO: (f32, f32) = (260.0, 180.0);

/// Posición y medida, en píxeles.
type Sitio = ((i32, i32), (i32, i32));

pub(super) struct Visor {
    ui: ui::Visor,
    original: DynamicImage,
    /// Dónde estaban el cursor y la ventana al empezar a arrastrar.
    agarre: Cell<((i32, i32), (i32, i32))>,
    /// Dónde volver al salir de pantalla completa.
    antes: Cell<Option<Sitio>>,
}

impl Drop for Visor {
    fn drop(&mut self) {
        // Slint mantiene viva una ventana mientras se ve.
        let _ = self.ui.hide();
    }
}

impl Visor {
    /// Abre la imagen centrada en el monitor donde está `cerca`.
    pub(super) fn abrir(ruta: &Path, a: &Ajustes, cerca: HWND) -> Result<Rc<Visor>> {
        let original = std::fs::read(ruta)
            .map_err(Into::into)
            .and_then(|b| calco_nucleo::abrir_imagen(&b))
            .context("No se pudo abrir la imagen")?;
        let ui = ui::Visor::new()?;
        ventana::tenir(&ui.global::<ui::Tema>(), a);
        let v = Rc::new(Visor { ui, original, agarre: Cell::default(), antes: Cell::default() });
        let m = sistema::monitor_de(cerca);
        let tope = ((m.libre.ancho() as f32 * PARTE) as u32, (m.libre.alto() as f32 * PARTE) as u32);
        let (ancho, alto) = v.dibujar(tope, false, m.escala);
        let medida =
            ((ancho as i32).max((MINIMO.0 * m.escala) as i32), (alto as i32).max((MINIMO.1 * m.escala) as i32));
        let donde = (centrar(medida, m.libre), medida);
        v.ui.window().set_position(slint::PhysicalPosition::new(donde.0.0, donde.0.1));
        v.ui.window().set_size(PhysicalSize::new(medida.0 as u32, medida.1 as u32));
        v.conectar();
        v.ui.show()?;
        v.terminar(donde, 50);
        Ok(v)
    }

    /// Lo que solo se puede hacer con la ventana ya creada: Slint la crea un poco después de pedirla.
    fn terminar(self: &Rc<Self>, donde: Sitio, intentos: u32) {
        if let Some(h) = self.hwnd() {
            ventana::enmarcar(h);
            mover(h, donde);
            pegar::poner_delante(h);
        } else if intentos > 0 {
            let debil = Rc::downgrade(self);
            slint::Timer::single_shot(Duration::from_millis(5), move || {
                if let Some(v) = debil.upgrade() {
                    v.terminar(donde, intentos - 1);
                }
            });
        }
    }

    fn conectar(self: &Rc<Self>) {
        macro_rules! con {
            (|$v:ident| $e:expr) => {{
                let debil = Rc::downgrade(self);
                move || {
                    if let Some($v) = debil.upgrade() {
                        $e
                    }
                }
            }};
        }
        self.ui.on_agarrar(con!(|v| v.agarrar()));
        self.ui.on_arrastrar(con!(|v| v.arrastrar()));
        self.ui.on_ampliar(con!(|v| v.ampliar()));
        // Fuera de este aviso: al cerrarse deja de existir.
        self.ui.on_cerrar(|| en_la_ventana(|app| app.cerrar_visor()));
    }

    fn hwnd(&self) -> Option<HWND> {
        ventana::hwnd(self.ui.window())
    }

    fn agarrar(&self) {
        if let Some(h) = self.hwnd() {
            self.agarre.set((sistema::cursor(), sistema::rectangulo(h).0));
        }
    }

    fn arrastrar(&self) {
        let Some(h) = self.hwnd() else { return };
        let ((x0, y0), (izq, arr)) = self.agarre.get();
        let (x, y) = sistema::cursor();
        mover(h, ((izq + x - x0, arr + y - y0), sistema::rectangulo(h).1));
    }

    /// Pasa a pantalla completa, o vuelve.
    fn ampliar(&self) {
        let Some(h) = self.hwnd() else { return };
        let m = sistema::monitor_de(h);
        let (donde, completa) = match self.antes.take() {
            Some(d) => (d, false),
            None => {
                self.antes.set(Some(sistema::rectangulo(h)));
                (((m.entero.izq, m.entero.arr), (m.entero.ancho(), m.entero.alto())), true)
            }
        };
        self.dibujar((donde.1.0 as u32, donde.1.1 as u32), completa, m.escala);
        self.ui.set_completa(completa);
        ventana::redondear(h, !completa);
        mover(h, donde);
    }

    /// Prepara la imagen a la medida exacta: el dibujo por software reduce con dientes de sierra.
    fn dibujar(&self, tope: (u32, u32), crecer: bool, escala: f32) -> (u32, u32) {
        let (ancho, alto) = encajar_imagen((self.original.width(), self.original.height()), tope, crecer);
        let lista = if (ancho, alto) == (self.original.width(), self.original.height()) {
            self.original.to_rgba8()
        } else {
            self.original.resize_exact(ancho, alto, FilterType::Triangle).to_rgba8()
        };
        let b = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(lista.as_raw(), ancho, alto);
        self.ui.set_imagen(slint::Image::from_rgba8(b));
        self.ui.set_ancho_imagen(ancho as f32 / escala);
        self.ui.set_alto_imagen(alto as f32 / escala);
        (ancho, alto)
    }
}

fn centrar((ancho, alto): (i32, i32), a: Area) -> (i32, i32) {
    (a.izq + (a.ancho() - ancho) / 2, a.arr + (a.alto() - alto) / 2)
}

/// La medida más grande que cabe sin deformar la imagen. Solo pasa de su tamaño real si se pide.
fn encajar_imagen((ancho, alto): (u32, u32), tope: (u32, u32), crecer: bool) -> (u32, u32) {
    let (ancho, alto) = (f64::from(ancho.max(1)), f64::from(alto.max(1)));
    let cabe = (f64::from(tope.0) / ancho).min(f64::from(tope.1) / alto);
    let k = if crecer { cabe } else { cabe.min(1.0) };
    let lado = |l: f64| (l * k).round().max(1.0) as u32;
    (lado(ancho), lado(alto))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_imagen_cabe_sin_deformarse() {
        assert_eq!(encajar_imagen((3840, 2160), (1344, 728), false), (1294, 728));
        assert_eq!(encajar_imagen((1000, 4000), (1344, 728), false), (182, 728));
        // Una pequeña se ve a su tamaño, y a pantalla completa crece.
        assert_eq!(encajar_imagen((300, 200), (1344, 728), false), (300, 200));
        assert_eq!(encajar_imagen((300, 200), (1920, 1080), true), (1620, 1080));
        assert_eq!(encajar_imagen((9000, 1), (100, 100), false), (100, 1));
    }

    #[test]
    fn queda_en_el_centro_de_su_monitor() {
        let a = Area { izq: -1920, arr: 40, der: 0, aba: 1040 };
        assert_eq!(centrar((920, 500), a), (-1420, 290));
    }
}
