//! La ventana manejada con el teclado, dibujada en memoria: no aparece nada en pantalla.

use std::{cell::RefCell, rc::Rc};

use calco_app::{
    ui::{Acciones, Ayuda, Casilla, Fila, Guardados, Menus, Opcion, Opciones, Principal, Tema},
    ventana::{Vista, idiomas_al_traducir},
};
use calco_nucleo::{Ajustes, Elemento, Tipo};
use slint::{
    ComponentHandle, ModelRc, SharedString, VecModel,
    platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent, software_renderer::*},
};

struct EnMemoria(Rc<MinimalSoftwareWindow>);
impl Platform for EnMemoria {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

/// Una sola prueba: Slint admite una plataforma por proceso.
#[test]
fn se_maneja_con_el_teclado() {
    let v = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(EnMemoria(v.clone()))).unwrap();
    let ui = Principal::new().unwrap();
    let filas = (1..=30).map(|i| Fila {
        id: i,
        texto: format!("fila {i}").into(),
        disponible: i != 3,
        y: (i - 1) as f32 * 33.0,
        alto: 33.0,
        ..Fila::default()
    });
    ui.set_filas(ModelRc::new(VecModel::from(filas.collect::<Vec<_>>())));
    let hecho: Rc<RefCell<Vec<String>>> = Rc::default();
    let apuntar = |que: &'static str| {
        let h = hecho.clone();
        move |id: i32| h.borrow_mut().push(format!("{que} {id}"))
    };
    let a = ui.global::<Acciones>();
    a.on_pegar(apuntar("pegar"));
    a.on_fijar(apuntar("fijar"));
    a.on_borrar(apuntar("borrar"));
    ui.on_es_letra(|t| t.chars().next().is_some_and(char::is_alphanumeric));
    let h = hecho.clone();
    ui.on_buscar(move |t| h.borrow_mut().push(format!("buscar {t}")));
    let h = hecho.clone();
    ui.on_cerrar(move || h.borrow_mut().push("cerrar".into()));
    ui.show().unwrap();
    v.set_size(slint::PhysicalSize::new(364, 500));
    ui.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
    ui.invoke_preparar();

    let bajar = |t: SharedString| ui.window().dispatch_event(WindowEvent::KeyPressed { text: t });
    let subir = |t: SharedString| ui.window().dispatch_event(WindowEvent::KeyReleased { text: t });
    let tecla = |t: SharedString| {
        bajar(t.clone());
        subir(t);
    };
    let dicho = || std::mem::take(&mut *hecho.borrow_mut());

    tecla(Key::DownArrow.into());
    tecla(Key::Return.into());
    assert_eq!(dicho(), ["pegar 2"]);

    tecla(Key::DownArrow.into());
    tecla(Key::Return.into());
    assert!(dicho().is_empty(), "un archivo que ya no está no se pega");

    for _ in 0..50 {
        tecla(Key::DownArrow.into());
    }
    assert_eq!(ui.get_elegido(), 29, "no pasa del último");
    tecla(Key::PageUp.into());
    assert_eq!(ui.get_elegido(), 21);

    bajar(Key::Control.into());
    tecla("p".into());
    subir(Key::Control.into());
    tecla(Key::Delete.into());
    assert_eq!(dicho(), ["fijar 22", "borrar 22"]);

    tecla("a".into());
    tecla("ñ".into());
    assert_eq!(dicho(), ["buscar a", "buscar añ"]);
    tecla(Key::Delete.into());
    assert!(dicho().is_empty(), "con algo escrito, Supr es del buscador");

    // Con Tab se llega a los botones; Enter es suyo y escribir vuelve al buscador.
    ui.set_busca("".into());
    ui.set_elegido(0);
    let mut vueltas = 0;
    loop {
        tecla(Key::Tab.into());
        tecla(Key::Return.into());
        let d = dicho();
        vueltas += 1;
        if d == ["borrar 1"] {
            break;
        }
        assert!(vueltas < 12, "Tab no llega a Borrar: {d:?}");
        ui.set_pestana(0);
    }
    tecla("z".into());
    assert_eq!(dicho(), ["buscar z"]);

    // Con la hoja de la IA abierta, el teclado es suyo.
    let y = ui.global::<Ayuda>();
    let h = hecho.clone();
    y.on_aceptar(move || h.borrow_mut().push("aceptar ayuda".into()));
    let h = hecho.clone();
    y.on_cancelar(move || h.borrow_mut().push("cancelar ayuda".into()));
    y.set_estado(2);
    slint::platform::update_timers_and_animations();
    tecla(Key::Return.into());
    tecla("x".into());
    tecla(Key::Delete.into());
    tecla(Key::DownArrow.into());
    tecla(Key::Escape.into());
    assert_eq!(dicho(), ["aceptar ayuda", "cancelar ayuda"]);
    y.set_estado(0);
    slint::platform::update_timers_and_animations();
    tecla("w".into());
    assert_eq!(dicho().len(), 1, "al cerrarla se vuelve al buscador");

    los_idiomas_de_la_traduccion(&ui, &v);
    el_color_se_ve_al_momento_y_se_guarda_al_soltar(&ui, &v);
    dicho();

    // Guardados: dos carpetas por fila y, debajo, los textos.
    let g = ui.global::<Guardados>();
    let casillas = |ids: &[i32]| {
        let v: Vec<_> = ids.iter().map(|&id| Casilla { id, nombre: "x".into(), ..Casilla::default() }).collect();
        ModelRc::new(VecModel::from(v))
    };
    g.set_carpetas(casillas(&[1, 2, 3]));
    g.set_textos(casillas(&[10, 11]));
    g.on_abrir(apuntar("abrir"));
    g.on_pegar(apuntar("pegar guardado"));
    let h = hecho.clone();
    g.on_atras(move || h.borrow_mut().push("atrás".into()));
    let h = hecho.clone();
    g.on_borrar(move |carpeta, id| h.borrow_mut().push(format!("borrar {carpeta} {id}")));
    let h = hecho.clone();
    g.on_aceptar(move || h.borrow_mut().push("aceptar".into()));
    ui.set_busca("".into());
    ui.set_pestana(1);
    for (t, esperado) in [
        (Key::RightArrow, 1),
        (Key::LeftArrow, 0),
        (Key::DownArrow, 2),
        (Key::DownArrow, 3),
        (Key::DownArrow, 4),
        (Key::DownArrow, 4),
        (Key::UpArrow, 3),
        (Key::UpArrow, 2),
        (Key::UpArrow, 0),
    ] {
        tecla(t.into());
        assert_eq!(g.get_elegido(), esperado);
    }
    tecla(Key::Return.into());
    tecla(Key::Delete.into());
    tecla(Key::Backspace.into());
    g.set_elegido(4);
    tecla(Key::Return.into());
    assert_eq!(dicho(), ["abrir 1", "borrar true 1", "atrás", "pegar guardado 11"]);

    // Escribiendo un texto, las teclas son del texto; Esc deja la hoja sin cerrar Calco.
    g.set_hoja(2);
    v.draw_if_needed(|_| {});
    slint::platform::update_timers_and_animations();
    tecla("l".into());
    tecla("s".into());
    tecla(Key::Return.into());
    tecla(Key::Backspace.into());
    assert_eq!(g.get_contenido(), "ls");
    bajar(Key::Control.into());
    tecla(Key::Return.into());
    subir(Key::Control.into());
    assert_eq!(dicho(), ["aceptar"]);
    tecla(Key::Escape.into());
    assert_eq!((g.get_hoja(), dicho().len()), (0, 0));
    ui.set_pestana(0);

    tecla(Key::Escape.into());
    assert_eq!(dicho(), ["cerrar"]);

    llega_algo_con_la_ventana_abierta(&ui);

    // El menú de idiomas: las letras saltan sin mirar tildes, y Mayús no lo cierra.
    let o = ui.global::<Opciones>();
    let nombres = ["Alemán", "Árabe", "Español", "Estonio", "Japonés"];
    o.on_idiomas(move |_| {
        let una = |n: &&str| Opcion { valor: (*n).into(), nombre: (*n).into(), nota: "33 MB".into() };
        ModelRc::new(VecModel::from(nombres.iter().map(una).collect::<Vec<_>>()))
    });
    let h = hecho.clone();
    o.on_cambiar(move |clave, valor| h.borrow_mut().push(format!("{clave} {valor}")));
    o.set_idioma("Español".into());
    ui.set_pestana(2);
    for (teclas, elegido) in [
        (vec!["j".into()], "Japonés"),
        (vec!["e".into()], "Estonio"),
        (vec!["e".into(), "e".into()], "Español"),
        (vec![Key::Shift.into(), "A".into(), "a".into()], "Árabe"),
        (vec!["x".into()], "Español"),
        (vec![Key::Home.into()], "Alemán"),
        (vec![Key::End.into()], "Japonés"),
    ] {
        ui.invoke_abrir_menu("idioma".into());
        v.request_redraw();
        v.draw_if_needed(|r| _ = r.render(&mut vec![PremultipliedRgbaColor::default(); 364 * 500], 364));
        slint::platform::update_timers_and_animations();
        teclas.into_iter().for_each(&tecla);
        tecla(Key::Return.into());
        assert_eq!(dicho(), [format!("idioma {elegido}")]);
    }
    ui.set_pestana(0);

    // Guardar un resultado de la IA abre la hoja de la carpeta: se escribe su nombre, no una búsqueda.
    g.set_hoja(0);
    ui.set_pestana(0);
    y.set_estado(2);
    slint::platform::update_timers_and_animations();
    dicho();
    y.set_estado(0);
    ui.set_pestana(1);
    g.set_nombre("".into());
    g.set_hoja(1);
    // La hoja se construye al dibujar.
    v.request_redraw();
    let mut lienzo = vec![PremultipliedRgbaColor::default(); 364 * 500];
    v.draw_if_needed(|r| _ = r.render(&mut lienzo, 364));
    slint::platform::update_timers_and_animations();
    tecla("n".into());
    assert_eq!((g.get_nombre().as_str(), dicho().len()), ("n", 0));

    // «Acerca de Calco»: no se escribe detrás, y Esc vuelve sin cerrar la ventana.
    dicho();
    let o = ui.global::<Opciones>();
    ui.set_pestana(0);
    o.set_acerca(true);
    slint::platform::update_timers_and_animations();
    tecla("a".into());
    tecla(Key::Return.into());
    tecla(Key::Delete.into());
    tecla(Key::Escape.into());
    assert!(!o.get_acerca() && dicho().is_empty());
    tecla(Key::Escape.into());
    assert_eq!(dicho(), ["cerrar"]);
}

/// Con Tab se llega a los selectores; Esc cierra el menú sin cerrar la hoja.
fn los_idiomas_de_la_traduccion(ui: &Principal, v: &MinimalSoftwareWindow) {
    // Lo que aparece se construye al dibujar.
    let dibujar = || {
        slint::platform::update_timers_and_animations();
        v.request_redraw();
        let mut lienzo = vec![PremultipliedRgbaColor::default(); 364 * 500];
        v.draw_if_needed(|r| _ = r.render(&mut lienzo, 364));
        slint::platform::update_timers_and_animations();
    };
    let tecla = |t: SharedString| {
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: t.clone() });
        ui.window().dispatch_event(WindowEvent::KeyReleased { text: t });
        dibujar();
    };
    let (y, m) = (ui.global::<Ayuda>(), ui.global::<Menus>());
    let elegido: Rc<RefCell<Vec<String>>> = Rc::default();
    let e = elegido.clone();
    y.on_elegir_idioma(move |cual, c| e.borrow_mut().push(format!("{cual} {c}")));
    y.on_idiomas(|cual| idiomas_al_traducir((cual == "a").then_some("en")));
    y.set_traduccion(true);
    y.set_de("auto".into());
    y.set_a("es".into());
    y.set_estado(2);
    dibujar();
    // Cada vez se empieza desde la ventana, que es quien tiene el foco al cerrar un menú.
    let abrir = |tabuladores: usize| {
        for _ in 0..tabuladores {
            tecla(Key::Tab.into());
        }
        tecla(" ".into());
        m.get_abierto()
    };
    let mut origen = 1;
    while abrir(1) != "de" {
        origen += 1;
        assert!(origen < 40, "Tab no llega a los selectores");
    }
    tecla(Key::Escape.into());
    assert_eq!((m.get_abierto().as_str(), y.get_estado()), ("", 2));
    assert_eq!(abrir(origen + 1), "a");
    tecla(Key::DownArrow.into());
    tecla(Key::Return.into());
    assert_eq!(abrir(origen), "de");
    tecla(Key::DownArrow.into());
    tecla(Key::DownArrow.into());
    tecla(Key::Return.into());
    assert_eq!((*elegido.borrow()).join(", "), "a de, de en");
    assert_eq!(m.get_abierto(), "");
    y.set_traduccion(false);
    y.set_estado(0);
    slint::platform::update_timers_and_animations();
}

fn el_color_se_ve_al_momento_y_se_guarda_al_soltar(ui: &Principal, v: &MinimalSoftwareWindow) {
    let dibujar = || {
        slint::platform::update_timers_and_animations();
        v.request_redraw();
        let mut lienzo = vec![PremultipliedRgbaColor::default(); 364 * 500];
        v.draw_if_needed(|r| _ = r.render(&mut lienzo, 364));
        slint::platform::update_timers_and_animations();
    };
    let vista = Vista::nueva(ui);
    vista.poner_ajustes(&Ajustes { tema: calco_nucleo::Tema::Oscuro, ..Default::default() });
    let (o, m, t) = (ui.global::<Opciones>(), ui.global::<Menus>(), ui.global::<Tema>());
    let guardado: Rc<RefCell<Vec<String>>> = Rc::default();
    let g = guardado.clone();
    o.on_cambiar(move |clave, c| g.borrow_mut().push(format!("{clave} {c}")));
    let guardado = || std::mem::take(&mut *guardado.borrow_mut());
    ui.set_pestana(2);
    dibujar();
    ui.invoke_abrir_menu("color".into());
    dibujar();
    dibujar();

    // Con las flechas: al soltar la tecla.
    let marca = t.get_acento();
    let baja: SharedString = Key::DownArrow.into();
    for _ in 0..5 {
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: baja.clone() });
    }
    assert!(t.get_acento() != marca && guardado().is_empty());
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: baja });
    assert_eq!(guardado(), ["color #CB4D29"]);

    // Con el ratón, en el cuadro y hasta fuera de él: abajo a la izquierda es negro.
    let button = PointerEventButton::Left;
    let en = |x, y| slint::LogicalPosition::new(x, y);
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: en(200.0, 300.0) });
    ui.window().dispatch_event(WindowEvent::PointerPressed { position: en(200.0, 300.0), button });
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: en(5.0, 495.0) });
    let gris = t.get_acento();
    assert!(gris.red() == gris.green() && gris.red() > 100, "negro no se leería: {gris:?}");
    assert!(guardado().is_empty(), "arrastrando no se guarda");
    ui.window().dispatch_event(WindowEvent::PointerReleased { position: en(5.0, 495.0), button });
    assert_eq!(guardado(), ["color #000000"]);

    // El código, en cuanto está entero.
    ui.window().dispatch_event(WindowEvent::PointerPressed { position: en(200.0, 462.0), button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position: en(200.0, 462.0), button });
    let tecla = |t: SharedString| {
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: t.clone() });
        ui.window().dispatch_event(WindowEvent::KeyReleased { text: t });
    };
    ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Control.into() });
    tecla("a".into());
    ui.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Control.into() });
    for c in "7c3aed".chars() {
        assert!(guardado().is_empty());
        tecla(c.into());
    }
    assert_eq!(guardado(), ["color 7c3aed"]);

    tecla(Key::Escape.into());
    assert_eq!((m.get_abierto().as_str(), ui.get_pestana()), ("", 2), "Esc solo cierra la paleta");
    ui.invoke_preparar();
}

/// Enter y Supr deben actuar sobre lo que el usuario eligió, aunque la lista se mueva.
fn llega_algo_con_la_ventana_abierta(ui: &Principal) {
    let lista = |ids: &[i64]| -> Vec<Elemento> {
        let uno = |&id: &i64| Elemento {
            id,
            tipo: Tipo::Texto,
            texto: format!("elemento {id}"),
            html: None,
            imagen: None,
            miniatura: None,
            medidas: None,
            rutas: vec![],
            fijado: false,
            copiado: id,
        };
        ids.iter().map(uno).collect()
    };
    let vista = Vista::nueva(ui);
    ui.set_elegido(0);
    vista.poner(lista(&[3, 2, 1]), 0);
    ui.set_elegido(1);
    vista.poner(lista(&[4, 3, 2, 1]), 0);
    assert_eq!(ui.get_elegido(), 2, "sigue elegido el 2");
    vista.poner(lista(&[4, 3, 1]), 0);
    assert_eq!(ui.get_elegido(), 2, "si se borra, pasa al siguiente");
    ui.set_elegido(0);
    vista.poner(lista(&[5, 4, 3, 1]), 0);
    assert_eq!(ui.get_elegido(), 0, "sin moverse, manda lo último copiado");
}
