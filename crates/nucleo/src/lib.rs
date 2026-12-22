//! Núcleo de Calco: historial, ajustes y limpieza. No sabe nada de ventanas.

mod ajustes;
mod historial;
mod limpieza;
mod tipo;

pub use ajustes::{Ajustes, Atajo, Diseno, Limpieza, Tamano, Tema};
pub use historial::{Apertura, Elemento, Historial, miniatura};
pub use limpieza::{limpiar, limpiar_ahora};
pub use tipo::{MAX_IMAGEN, MAX_TEXTO, Nuevo, Tipo, cabe, clasificar};
