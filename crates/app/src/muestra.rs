//! `calco --muestra`: la ventana con datos de ejemplo, sin tocar el historial.
//!
//! `calco --muestra [lista|foco] [oscuro|claro] [s|m|l] [copiado|vacio|guardados|carpeta|nueva|texto|destino|borrar|ajustes|color|paleta|menu|modelos|idiomas|todos|memoria|dias|pregunta|aviso|acerca|sinfilee|trabajando|resultado|traducir|origen|destinos|retraducir|archivo|descarga|formatos|fallo|capturar|reunion|grabando|voces|indicador|marcador] [archivo.png]`
//! El color de Calco es `windows` o su código: `calco --muestra ajustes 2f9e5f`.
//! Con un archivo, guarda la imagen de la ventana y termina.

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use calco_nucleo::{Ajustes, Elemento, Guardados, Limpieza, Tipo, leer_color};
use slint::{
    ComponentHandle,
    platform::{PointerEventButton, WindowEvent},
};

use crate::{
    estante,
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
        rutas: match tipo {
            Tipo::Archivo => vec!["C:/no/existe/informe.pdf".into()],
            Tipo::Audio => vec![r"\\equipo\nota-de-voz.m4a".into()],
            _ => vec![],
        },
        fijado: i == 0,
        copiado: -min * MIN,
    };
    textos.into_iter().enumerate().map(elemento).collect()
}

/// Las carpetas del prototipo, en una carpeta temporal que se borra al terminar.
fn guardados(ui: &Principal, hay: &impl Fn(&str) -> bool) -> Result<()> {
    let d = std::env::temp_dir().join(format!("calco-muestra-{}", std::process::id()));
    let hecho = (|| {
        let (mut g, _) = Guardados::abrir(&d)?;
        let dev = g.crear_carpeta(None, "Dev", 4, "terminal")?;
        let trabajo = g.crear_carpeta(None, "Trabajo", 2, "briefcase")?;
        let prompts = g.crear_carpeta(None, "Prompts", 5, "book")?;
        for (n, c, i) in [("Python", 4, "python"), ("Rust", 0, "rust"), ("Docker", 3, "docker"), ("Git", 0, "git")] {
            g.crear_carpeta(Some(dev), n, c, i)?;
        }
        g.poner_texto(prompts, "Revisar código", "Revisa este cambio y dime solo los errores reales.")?;
        g.poner_texto(trabajo, "Saludo de correo", "Buenos días, quedo atento a sus comentarios.")?;
        for (t, c) in [
            ("Levantar y reconstruir", "docker compose up -d --build"),
            ("Ver registros", "docker compose logs -f"),
            ("Espacio ocupado", "docker system df"),
        ] {
            g.poner_texto(dev, t, c)?;
        }
        estante::preparar(ui);
        let dentro = hay("carpeta") || hay("texto");
        estante::poner(ui, &g, dentro.then_some(dev), "");
        estante::poner_destinos(ui, &g, None);
        anyhow::Ok(())
    })();
    let _ = std::fs::remove_dir_all(&d);
    hecho?;
    let p = ui.global::<crate::ui::Guardados>();
    p.set_color(3);
    p.set_icono("docker".into());
    for (que, hoja, titulo) in [
        ("guardados", 0, ""),
        ("carpeta", 0, ""),
        ("nueva", 1, "Carpeta nueva"),
        ("texto", 2, "Texto nuevo"),
        ("destino", 3, "Guardar en…"),
        ("borrar", 4, "¿Borrar «Dev»?"),
    ] {
        if hay(que) {
            ui.set_pestana(1);
            p.set_titulo(titulo.into());
            p.set_pregunta("Se borrarán también los 3 textos que contiene.".into());
            p.set_hoja(hoja);
        }
    }
    Ok(())
}

/// Las hojas de la IA y del conversor.
fn ayuda(ui: &Principal, hay: &impl Fn(&str) -> bool) {
    let a = ui.global::<crate::ui::Ayuda>();
    let texto = "La reunión se ha trasladado al jueves a las diez de la mañana. Por favor, traigan el presupuesto impreso, el contrato firmado y la lista de invitados.\n\nGracias. ¡Nos vemos mañana!";
    for (que, estado, titulo, detalle, texto) in [
        ("traducir", 2, "Traducción", "", texto),
        ("trabajando", 1, "Transcribiendo", "La primera vez tarda un poco más.", ""),
        ("resultado", 2, "Traducción", "", texto),
        (
            "archivo",
            2,
            "Convertido",
            "Ya está copiado. También queda en la carpeta Calco de Descargas.",
            "Imagen 2026-12-22 10.15.03.webp",
        ),
        (
            "descarga",
            3,
            "Descargar 148 MB",
            "Hace falta ONNX Runtime y VersorMT-EU10. Solo se descarga esta vez; después funciona sin internet.",
            "",
        ),
        ("formatos", 4, "Convertir a…", "nota-de-voz.m4a", ""),
        ("fallo", 5, "No se pudo", "No se oye ninguna voz en el audio", ""),
    ] {
        if hay(que) {
            a.set_titulo(titulo.into());
            a.set_detalle(detalle.into());
            a.set_texto(texto.into());
            a.set_archivo(que == "archivo");
            a.set_avance(0.4);
            a.set_hay_mas(true);
            a.set_con_fondo(hay("fondo"));
            a.set_formatos(ventana::opciones(
                ["mp3", "wav", "ogg", "flac", "opus"].map(|f| (f.into(), f.to_uppercase())).into_iter(),
            ));
            a.set_estado(estado);
        }
    }
    // Un clic en su selector abre cada menú, como en la ventana de verdad.
    let menu = [("origen", 0.25), ("destinos", 0.75)].into_iter().find(|(que, _)| hay(que));
    if menu.is_none() && !hay("retraducir") && !hay("traducir") {
        return;
    }
    a.set_titulo("Traducción".into());
    a.set_texto(texto.into());
    a.set_original("The meeting has been moved to Thursday at ten in the morning. Please bring the printed budget, the signed contract and the list of guests. Thank you. See you tomorrow!".into());
    a.set_de("auto".into());
    a.set_a("es".into());
    // El nombre más largo, para ver que cabe.
    a.set_de_nombre(if hay("retraducir") { "Neerlandés (auto)" } else { "Inglés (auto)" }.into());
    a.set_a_nombre(if hay("retraducir") { "Portugués" } else { "Español" }.into());
    a.set_traduccion(true);
    a.set_rehaciendo(hay("retraducir"));
    a.set_avance(0.4);
    a.on_idiomas(|cual| ventana::idiomas_al_traducir((cual == "a").then_some("en")));
    a.set_estado(2);
    if let Some((_, donde)) = menu {
        let debil = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(200), move || {
            let Some(ui) = debil.upgrade() else { return };
            let (position, button) =
                (slint::LogicalPosition::new(ui.get_ancho() * donde, 77.0), PointerEventButton::Left);
            ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
            ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
        });
    }
}

/// Capturar audio: la hoja en sus dos modos y la tira de cuando está en marcha.
fn captura(ui: &Principal, hay: &impl Fn(&str) -> bool) {
    let c = ui.global::<crate::ui::Captura>();
    c.set_nombre_libre("Reunión 1 - 28-12-26".into());
    c.set_hoja(hay("capturar") || hay("reunion"));
    if hay("grabando") {
        c.set_fase(if hay("pausa") { 3 } else { 2 });
        c.set_reunion(true);
        c.set_tiempo("12:34".into());
    }
}

/// Las ventanas de mientras se graba: `indicador [clip|pausa|copiado|guardada|largo]` y
/// `marcador [clip|pausa|abierto|derecha]`.
fn flotante(args: &[String], hay: &impl Fn(&str) -> bool) -> Result<()> {
    let mut ajustes = Ajustes::default();
    ventana::cambiar(&mut ajustes, "tema", if hay("claro") { "claro" } else { "oscuro" });
    for c in args.iter().filter(|a| *a == "windows" || leer_color(a).is_some()) {
        ventana::cambiar(&mut ajustes, "color", c);
    }
    let fase = if hay("pausa") { 3 } else { 2 };
    let (tiempo, nota, frase) = match (hay("clip"), fase) {
        (true, _) => ("1:24", " de 5:00", "publicamos la versión nueva y avisamos a los clientes."),
        (_, 3) => ("12:44", " en pausa", "No se está grabando"),
        _ => ("12:44", " · guardado hace 14 s", "publicamos la versión nueva y avisamos a los clientes."),
    };
    if hay("marcador") {
        let v = crate::ui::Marcador::new()?;
        ventana::tenir(&v.global::<crate::ui::Tema>(), &ajustes);
        v.set_reunion(!hay("clip"));
        v.set_fase(fase);
        v.set_tiempo(tiempo.into());
        v.set_derecha(hay("derecha"));
        v.show()?;
        // Sin el ratón encima se cerraría antes de la foto.
        let (debil, abierto) = (v.as_weak(), hay("abierto"));
        slint::Timer::single_shot(Duration::from_millis(200), move || {
            if let Some(v) = debil.upgrade() {
                v.set_abierto(abierto);
            }
        });
        fotografiar(args, &v);
        slint::run_event_loop()?;
        return Ok(());
    }
    let v = crate::ui::Indicador::new()?;
    ventana::tenir(&v.global::<crate::ui::Tema>(), &ajustes);
    v.set_reunion(!hay("clip"));
    v.set_fase(fase);
    v.set_tiempo(tiempo.into());
    v.set_nota(nota.into());
    v.set_frase(crate::app::captura::ultimas(frase, if hay("clip") { 42 } else { 34 }).into());
    for (que, bien, t) in [
        ("copiado", true, "Copiado. Pégalo con Ctrl + V"),
        ("guardada", true, "Guardada: Reunión 1 - 28-12-26"),
        (
            "largo",
            false,
            "Windows no deja usar el micrófono. Actívalo en Configuración, Privacidad y seguridad, Micrófono",
        ),
    ] {
        if hay(que) {
            v.set_bien(bien);
            v.set_con_abrir(que == "guardada");
            v.set_aviso(t.into());
        }
    }
    v.show()?;
    fotografiar(args, &v);
    slint::run_event_loop()?;
    Ok(())
}

/// Si se pidió un archivo, guarda la imagen de la ventana y termina.
fn fotografiar<V: ComponentHandle + 'static>(args: &[String], v: &V) {
    let Some(ruta) = args.iter().find(|a| a.ends_with(".png") && !a.ends_with(".mini.png")).cloned() else { return };
    let debil = v.as_weak();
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

pub fn correr(args: &[String]) -> Result<()> {
    ventana::preparar_slint()?;
    let hay = |t: &str| args.iter().any(|a| a == t);
    if hay("indicador") || hay("marcador") {
        return flotante(args, &hay);
    }
    let ui = Principal::new()?;
    let mut ajustes = Ajustes { atajo: Some(calco_nucleo::Atajo::WinV), ..Ajustes::default() };
    for (clave, valores) in
        [("diseno", ["lista", "foco", ""]), ("tema", ["oscuro", "claro", ""]), ("tamano", ["s", "m", "l"])]
    {
        for v in valores.into_iter().filter(|v| hay(v)) {
            ventana::cambiar(&mut ajustes, clave, v);
        }
    }
    if hay("reunion") {
        ventana::cambiar(&mut ajustes, "captura-modo", "reunion");
    }
    if hay("dias") {
        ajustes.limpieza = Limpieza::CadaDias(4);
    }
    for c in args.iter().filter(|a| *a == "windows" || leer_color(a).is_some()) {
        ventana::cambiar(&mut ajustes, "color", c);
    }
    let vista = Vista::nueva(&ui);
    vista.poner_ajustes(&ajustes);
    vista.poner_convertibles(["pdf", "m4a"].map(String::from).into());
    let mini = args.iter().find(|a| a.ends_with(".mini.png")).map(PathBuf::from);
    vista.poner(if hay("vacio") { vec![] } else { ejemplos(mini) }, 0);
    ui.global::<Acciones>().on_pegar(|_| {});
    ui.on_cerrar(|| drop(slint::quit_event_loop()));
    ui.show()?;
    vista.vestir(&ajustes);
    ui.invoke_preparar();
    ui.set_elegido(2);
    let menus = [
        ("menu", "limpieza"),
        ("modelos", "transcriptor"),
        ("idiomas", "idioma"),
        ("todos", "idioma"),
        ("memoria", "reposo"),
        ("paleta", "color"),
    ];
    let menu = menus.into_iter().find(|(que, _)| hay(que));
    ui.global::<crate::ui::Opciones>().on_idiomas(|todos| {
        let v = ventana::idiomas(&Ajustes::default(), std::path::Path::new("C:/no/existe"), todos);
        slint::ModelRc::new(slint::VecModel::from(v))
    });
    let suyos = ["ajustes", "color", "sinfilee", "dias", "voces"];
    ui.set_pestana(if menu.is_some() || suyos.into_iter().any(&hay) { 2 } else { 0 });
    guardados(&ui, &hay)?;
    ayuda(&ui, &hay);
    captura(&ui, &hay);
    if hay("voces") {
        ui.invoke_ver_modelos();
    }
    ui.global::<crate::ui::Opciones>().set_filee(!hay("sinfilee"));
    ui.global::<crate::ui::Opciones>().set_acerca(hay("acerca"));
    if let Some((_, cual)) = menu {
        ui.invoke_abrir_menu(cual.into());
        if hay("todos") {
            let o = ui.global::<crate::ui::Opciones>();
            ui.global::<crate::ui::Menus>().set_opciones(o.invoke_idiomas(true));
        }
    }
    ui.set_preguntar(hay("pregunta"));
    if hay("aviso") {
        ui.invoke_avisar("Copiado. Esa ventana es de administrador: pégalo tú con Ctrl + V".into());
    }
    fotografiar(args, &ui);
    slint::run_event_loop()?;
    Ok(())
}
