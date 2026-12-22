//! El icono junto al reloj.

use std::sync::Arc;

use anyhow::{Context, Result};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

#[derive(Debug, Clone, Copy)]
pub enum Orden {
    Abrir,
    /// Dejar de registrar lo que se copia, o volver a hacerlo.
    Pausar,
    Acerca,
    Salir,
}

/// Pone el icono. Desaparece al soltar lo que devuelve.
pub fn poner(ordenar: impl Fn(Orden) + Send + Sync + Clone + 'static) -> Result<TrayIcon> {
    let dibujo = image::load_from_memory(include_bytes!("../../../assets/icono.png"))?;
    let dibujo = dibujo.resize_exact(32, 32, image::imageops::FilterType::Lanczos3).into_rgba8();
    let icono = Icon::from_rgba(dibujo.into_raw(), 32, 32)?;

    let abrir = MenuItem::new("Abrir Calco", true, None);
    let pausar = CheckMenuItem::new("Pausar el registro", true, false, None);
    let acerca = MenuItem::new("Acerca de Calco", true, None);
    let salir = MenuItem::new("Salir", true, None);
    let menu = Menu::with_items(&[&abrir, &pausar, &PredefinedMenuItem::separator(), &acerca, &salir])?;

    let (id_abrir, id_pausar, id_acerca) = (abrir.id().clone(), pausar.id().clone(), acerca.id().clone());
    let o = ordenar.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        o(match e.id {
            i if i == id_abrir => Orden::Abrir,
            i if i == id_pausar => Orden::Pausar,
            i if i == id_acerca => Orden::Acerca,
            _ => Orden::Salir,
        });
    })));
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            ordenar(Orden::Abrir);
        }
    }));
    TrayIconBuilder::new()
        .with_icon(icono)
        .with_tooltip("Calco")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .context("no se pudo poner el icono junto al reloj")
}
