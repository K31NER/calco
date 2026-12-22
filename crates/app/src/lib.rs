//! Las piezas de Calco que hablan con Windows.

pub mod app;
pub mod atajo;
pub mod bandeja;
pub mod muestra;
pub mod pegar;
pub mod portapapeles;
pub mod sistema;
pub mod ventana;

/// Lo que genera Slint a partir de `ui/`.
#[allow(clippy::all, clippy::pedantic)]
pub mod ui {
    slint::include_modules!();
}
