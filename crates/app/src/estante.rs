//! Lo que enseña la pestaña Guardados.

use calco_nucleo::{Carpeta, Guardados, Texto};
use slint::{Color, ComponentHandle, ModelRc, VecModel};

use crate::{
    iconos,
    ui::{self, Casilla, Principal},
};

/// La paleta del prototipo. Se guarda la posición: no cambiar el orden.
const COLORES: [u32; 8] = [0xC8452C, 0xB7791F, 0x2E7D4F, 0x1F7A8C, 0x2F62C9, 0x7A4FC0, 0xB83B74, 0x5B6470];

fn color(n: u8) -> Color {
    Color::from_argb_encoded(0xFF00_0000 | COLORES[usize::from(n) % COLORES.len()])
}

fn modelo<T: Clone + 'static>(v: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v.into_iter().collect::<Vec<_>>()))
}

/// Lo que no cambia: colores e iconos.
pub fn preparar(ui: &Principal) {
    let g = ui.global::<ui::Guardados>();
    g.set_colores(modelo((0..COLORES.len() as u8).map(color)));
    g.set_iconos(modelo(iconos::nombres().map(Into::into)));
    g.on_dibujo(|n| iconos::dibujo(&n));
}

/// Enseña una carpeta (`None`: la raíz) o, si hay algo escrito, lo que se encuentra.
pub fn poner(ui: &Principal, g: &Guardados, actual: Option<u32>, busca: &str) {
    let v = ui.global::<ui::Guardados>();
    let abierta = actual.and_then(|id| g.carpeta(id));
    v.set_actual(abierta.map(casilla).unwrap_or_default());
    v.set_admite_carpetas(g.admite_carpetas(actual));
    if busca.trim().is_empty() {
        let (carpetas, textos) = abierta.map_or((g.raiz(), &[][..]), |c| (&c.carpetas, &c.textos));
        v.set_carpetas(modelo(carpetas.iter().map(casilla)));
        v.set_textos(modelo(textos.iter().map(renglon)));
    } else {
        v.set_carpetas(ModelRc::default());
        let hallado = |(t, donde): (&Texto, u32)| {
            let c = g.carpeta(donde).map(casilla).unwrap_or_default();
            Casilla { lugar: g.ruta(donde).join(" / ").into(), color: c.color, icono: c.icono, ..renglon(t) }
        };
        v.set_textos(modelo(g.buscar(busca).into_iter().take(200).map(hallado)));
    }
    let ultimo = (slint::Model::row_count(&v.get_carpetas()) + slint::Model::row_count(&v.get_textos())).max(1) - 1;
    v.set_elegido(v.get_elegido().clamp(0, ultimo as i32));
}

/// Las carpetas donde se puede dejar un texto; primero, la última usada.
pub fn poner_destinos(ui: &Principal, g: &Guardados, menos: Option<u32>) {
    let mut l: Vec<Casilla> = (g.todas().into_iter().filter(|c| Some(c.id) != menos))
        .map(|c| Casilla { nombre: g.ruta(c.id).join(" / ").into(), detalle: "".into(), ..casilla(c) })
        .collect();
    if let Some(i) = l.iter().position(|c| Some(c.id as u32) == g.ultima()) {
        let mut u = l.remove(i);
        u.detalle = "La última".into();
        l.insert(0, u);
    }
    ui.global::<ui::Guardados>().set_destinos(modelo(l));
}

fn casilla(c: &Carpeta) -> Casilla {
    Casilla {
        id: c.id as i32,
        nombre: (&c.nombre).into(),
        detalle: contenido(c.carpetas.len(), c.textos.len()).into(),
        lugar: "".into(),
        color: color(c.color),
        icono: (&c.icono).into(),
    }
}

fn renglon(t: &Texto) -> Casilla {
    let linea: String =
        t.contenido.split_whitespace().take(60).collect::<Vec<_>>().join(" ").chars().take(200).collect();
    Casilla { id: t.id as i32, nombre: t.nombre().into(), detalle: linea.into(), ..Default::default() }
}

pub fn contenido(carpetas: usize, textos: usize) -> String {
    let de = |n: usize, uno: &str, varios: &str| format!("{n} {}", if n == 1 { uno } else { varios });
    match (carpetas, textos) {
        (0, 0) => "Vacía".into(),
        (0, t) => de(t, "texto", "textos"),
        (c, 0) => de(c, "carpeta", "carpetas"),
        (c, t) => format!("{}, {}", de(c, "carpeta", "carpetas"), de(t, "texto", "textos")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dice_lo_que_contiene() {
        for (c, t, dice) in
            [(0, 0, "Vacía"), (0, 1, "1 texto"), (0, 3, "3 textos"), (1, 0, "1 carpeta"), (2, 1, "2 carpetas, 1 texto")]
        {
            assert_eq!(contenido(c, t), dice);
        }
    }
}
