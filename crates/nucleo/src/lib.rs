//! Núcleo de Calco: historial, guardados, ajustes y limpieza. No sabe nada de ventanas.

mod ajustes;
pub mod archivo;
pub mod captura;
mod color;
mod guardados;
mod historial;
pub mod ia;
pub mod idiomas;
mod limpieza;
mod medio;
mod tipo;

pub use ajustes::{Ajustes, Atajo, Diseno, Limpieza, Reposo, Salida, Tamano, Tema};
pub use color::{Color, MARCA, contraste, leer_color, legible};
pub use guardados::{Carpeta, Guardados, Texto};
pub use historial::{Apertura, Elemento, Historial, Miniatura, miniatura, plano};
pub use limpieza::{limpiar, limpiar_ahora};
pub use medio::{Medio, abrir_imagen, en_la_web, es_imagen, reconocer};
pub use tipo::{MAX_IMAGEN, MAX_TEXTO, Nuevo, Tipo, cabe, clasificar};
