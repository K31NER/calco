//! `calco --muestra`: la ventana con datos de ejemplo, sin tocar el historial.
//!
//! `calco --muestra [lista|foco] [oscuro|claro] [s|m|l] [copiado|vacio|ajustes|menu|dias|pregunta|aviso] [archivo.png]`
//! Con un archivo, guarda la imagen de la ventana y termina.

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use calco_nucleo::{Ajustes, Elemento, Limpieza, Tipo};
use slint::ComponentHandle;

use crate::{
    ui::{Acciones, Principal},
    ventana::{self, Vista},
};

const MIN: i64 = 60_000;

fn ejemplos(miniatura: Option<PathBuf>) -> Vec<Elemento> {
    let textos: [(Tipo, &str, i64); 9] = [
        (Tipo::Comando, "docker compose up -d --build", 1),
        (Tipo::Imagen, "", 4),
        (
            Tipo::Texto,
            "The meeting has been moved to Thursday at ten in the morning. Please bring the printed budget, the signed contract and the list of guests, because we will not have a projector and the room is small. The meeting should not take more than an hour, but keep the whole morning free just in case the client arrives late again, as happened last time.",
            12,
        ),
        (Tipo::Audio, "nota-de-voz.m4a", 20),
        (Tipo::Enlace, "https://huggingface.co/software-mansion/versorMT-EU10", 60),
        (Tipo::Html, "Producto\tTotal\nTeclado\t45", 120),
        (Tipo::Texto, "La reunión con el equipo es el jueves a las diez.", 1500),
        (Tipo::Comando, "cargo clippy --all-targets -- -D warnings", 1600),
        (Tipo::Archivo, "informe.pdf", 3000),
    ];
    let elemento = |(i, (tipo, texto, min)): (usize, (Tipo, &str, i64))| Elemento {
        id: i as i64 + 1,
        tipo,
        texto: texto.into(),
        html: None,
        imagen: None,
        miniatura: miniatura.clone().filter(|_| tipo == Tipo::Imagen),
        medidas: (tipo == Tipo::Imagen).then_some((1077, 595)),
        rutas: if tipo == Tipo::Archivo { vec!["C:/no/existe/informe.pdf".into()] } else { vec![] },
        fijado: i == 0,
        copiado: -min * MIN,
    };
    textos.into_iter().enumerate().map(elemento).collect()
}

pub fn correr(args: &[String]) -> Result<()> {
    ventana::preparar_slint()?;
    let ui = Principal::new()?;
    let hay = |t: &str| args.iter().any(|a| a == t);
    let mut ajustes = Ajustes { atajo: Some(calco_nucleo::Atajo::WinV), ..Ajustes::default() };
    for (clave, valores) in
        [("diseno", ["lista", "foco", ""]), ("tema", ["oscuro", "claro", ""]), ("tamano", ["s", "m", "l"])]
    {
        for v in valores.into_iter().filter(|v| hay(v)) {
            ventana::cambiar(&mut ajustes, clave, v);
        }
    }
    if hay("dias") {
        ajustes.limpieza = Limpieza::CadaDias(4);
    }
    let vista = Vista::nueva(&ui);
    vista.poner_ajustes(&ajustes);
    let mini = args.iter().find(|a| a.ends_with(".mini.png")).map(PathBuf::from);
    vista.poner(if hay("vacio") { vec![] } else { ejemplos(mini) }, 0);
    ui.global::<Acciones>().on_pegar(|_| {});
    ui.on_cerrar(|| drop(slint::quit_event_loop()));
    ui.show()?;
    vista.vestir(&ajustes);
    ui.invoke_preparar();
    ui.set_elegido(2);
    ui.set_pestana(i32::from(hay("ajustes") || hay("menu") || hay("dias")));
    ui.set_menu(hay("menu"));
    ui.set_preguntar(hay("pregunta"));
    if hay("aviso") {
        ui.invoke_avisar("Copiado. Esa ventana es de administrador: pégalo tú con Ctrl + V".into());
    }
    if let Some(ruta) = args.iter().find(|a| a.ends_with(".png") && !a.ends_with(".mini.png")).cloned() {
        let debil = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(400), move || {
            if let Some(foto) = debil.upgrade().and_then(|u| u.window().take_snapshot().ok()) {
                let (w, h) = (foto.width(), foto.height());
                if let Err(e) = image::save_buffer(&ruta, foto.as_bytes(), w, h, image::ColorType::Rgba8) {
                    eprintln!("no se guardó {ruta}: {e}");
                }
            }
            let _ = slint::quit_event_loop();
        });
    }
    slint::run_event_loop()?;
    Ok(())
}
