//! Núcleo de Calco: historial, guardados, ajustes y limpieza. No sabe nada de ventanas.

mod ajustes;
mod archivo;
mod guardados;
mod historial;
pub mod ia;
mod limpieza;
mod tipo;

pub use ajustes::{Ajustes, Atajo, Diseno, Limpieza, Reposo, Tamano, Tema};
pub use guardados::{Carpeta, Guardados, Texto};
pub use historial::{Apertura, Elemento, Historial, miniatura};
pub use limpieza::{limpiar, limpiar_ahora};
pub use tipo::{MAX_IMAGEN, MAX_TEXTO, Nuevo, Tipo, cabe, clasificar};
