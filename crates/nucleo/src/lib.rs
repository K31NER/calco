//! Núcleo de Calco: historial, ajustes y limpieza. No sabe nada de ventanas.

mod historial;
mod tipo;

pub use historial::{Apertura, Elemento, Historial};
pub use tipo::{Nuevo, Tipo, cabe, clasificar};
