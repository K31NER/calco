//! Las piezas de Calco que hablan con Windows.

pub mod atajo;
pub mod muestra;
pub mod portapapeles;
pub mod ventana;

/// Lo que genera Slint a partir de `ui/`.
#[allow(clippy::all, clippy::pedantic)]
pub mod ui {
    slint::include_modules!();
}
