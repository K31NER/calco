//! Contra el portapapeles de Windows de verdad, pero en una estación de ventanas propia:
//! cada una tiene el suyo, así que no se toca lo que el usuario tenga copiado.

use std::{path::PathBuf, ptr::null, sync::OnceLock, sync::mpsc, time::Duration};

use calco_app::portapapeles::{copiar, escribir, escuchar, leer};
use calco_nucleo::{Elemento, Historial, Nuevo, Tipo};
use serial_test::serial;
use windows_sys::Win32::{
    Foundation::GENERIC_ALL,
    System::{DataExchange::*, Memory::*, Ole::*, StationsAndDesktops::*},
};

fn aislar() {
    static ESCRITORIO: OnceLock<usize> = OnceLock::new();
    let e = *ESCRITORIO.get_or_init(|| unsafe {
        let estacion = CreateWindowStationW(null(), 0, GENERIC_ALL, null());
        assert!(!estacion.is_null() && SetProcessWindowStation(estacion) != 0, "sin estación propia");
        let nombre: Vec<u16> = "Default\0".encode_utf16().collect();
        let e = CreateDesktopW(nombre.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
        assert!(!e.is_null(), "sin escritorio propio");
        e as usize
    });
    unsafe { assert!(SetThreadDesktop(e as _) != 0) };
}

/// Pone formatos a mano, como lo haría otro programa.
fn poner(formatos: &[(u32, &[u8])]) {
    unsafe {
        assert!(OpenClipboard(std::ptr::null_mut()) != 0);
        EmptyClipboard();
        for (f, datos) in formatos {
            let h = GlobalAlloc(GMEM_MOVEABLE, datos.len());
            let p = GlobalLock(h);
            std::ptr::copy_nonoverlapping(datos.as_ptr(), p.cast(), datos.len());
            GlobalUnlock(h);
            assert!(!SetClipboardData(*f, h).is_null());
        }
        CloseClipboard();
    }
}

fn formato(nombre: &str) -> u32 {
    let n: Vec<u16> = nombre.encode_utf16().chain([0]).collect();
    unsafe { RegisterClipboardFormatW(n.as_ptr()) }
}

fn utf16(t: &str) -> Vec<u8> {
    t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn elemento(tipo: Tipo, texto: &str) -> Elemento {
    Elemento {
        id: 1,
        tipo,
        texto: texto.into(),
        html: None,
        imagen: None,
        miniatura: None,
        medidas: None,
        rutas: vec![],
        fijado: false,
        copiado: 0,
    }
}

#[test]
#[serial]
fn ida_y_vuelta_de_texto() {
    aislar();
    let t = "Reunión 🚀 a las 10\r\n\tcon ñ y «comillas»\r\n";
    escribir(&elemento(Tipo::Texto, t)).unwrap();
    assert_eq!(leer().unwrap(), Some(Nuevo::Texto(t.into())));
}

#[test]
#[serial]
fn ida_y_vuelta_de_imagen() {
    aislar();
    let d = tempfile::TempDir::new().unwrap();
    let ruta = d.path().join("a.png");
    let original =
        image::RgbaImage::from_fn(31, 17, |x, y| image::Rgba([x as u8 * 8, y as u8 * 15, 77, (x * 8) as u8]));
    original.save(&ruta).unwrap();
    escribir(&Elemento { imagen: Some(ruta), ..elemento(Tipo::Imagen, "") }).unwrap();
    let Some(Nuevo::Imagen { png, ancho, alto }) = leer().unwrap() else { panic!() };
    assert_eq!((ancho, alto), (31, 17));
    assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8(), original);
}

/// Una captura llega como mapa de bits, y muchos programas dejan la transparencia a cero.
#[test]
#[serial]
fn un_mapa_de_bits_sin_transparencia_sale_opaco() {
    aislar();
    let mut dib = Vec::new();
    for v in [40i32, 2, 1] {
        dib.extend(v.to_le_bytes());
    }
    dib.extend([1, 0, 32, 0]);
    dib.extend([0; 24]);
    dib.extend([255, 0, 0, 0, 0, 0, 255, 0]); // azul y rojo, en BGRA
    poner(&[(CF_DIB as u32, &dib)]);
    let Some(Nuevo::Imagen { png, .. }) = leer().unwrap() else { panic!() };
    let i = image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!((i.get_pixel(0, 0).0, i.get_pixel(1, 0).0), ([0, 0, 255, 255], [255, 0, 0, 255]));
}

#[test]
#[serial]
fn html_trae_su_texto() {
    aislar();
    let html = "<b>Año</b> <i>ñ</i>";
    escribir(&Elemento { html: Some(html.into()), ..elemento(Tipo::Html, "Año ñ") }).unwrap();
    assert_eq!(leer().unwrap(), Some(Nuevo::Html { html: html.into(), texto: "Año ñ".into() }));
}

/// Así copian los navegadores.
#[test]
#[serial]
fn una_imagen_de_la_web() {
    aislar();
    let html = |t: &str| {
        let cabecera =
            "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000122\r\nEndFragment:";
        let c = format!("{cabecera}{:010}\r\n", 122 + t.len());
        format!("{c:<122}{t}").into_bytes()
    };
    let img = html(r#"<img class="x" alt='a>b' src="https://a.com/f.png?a=1&amp;b=2"/>"#);
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(3, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
    // «Copiar imagen»: llega la imagen.
    poner(&[(formato("HTML Format"), &img), (formato("PNG"), png.get_ref())]);
    assert!(matches!(leer().unwrap(), Some(Nuevo::Imagen { ancho: 3, alto: 2, .. })));
    // Seleccionada en la página y copiada: solo llega su dirección.
    poner(&[(formato("HTML Format"), &img)]);
    assert_eq!(leer().unwrap(), Some(Nuevo::Texto("https://a.com/f.png?a=1&b=2".into())));
    for otro in [r#"<img src="data:image/png;base64,AAAA">"#, "<p></p>", "<img>"] {
        poner(&[(formato("HTML Format"), &html(otro))]);
        assert_eq!(leer().unwrap(), None, "{otro}");
    }
}

#[test]
#[serial]
fn ida_y_vuelta_de_archivos() {
    aislar();
    let rutas = vec![PathBuf::from("C:\\a\\Año.mp3"), PathBuf::from("C:\\b.txt")];
    escribir(&Elemento { rutas: rutas.clone(), ..elemento(Tipo::Archivo, "") }).unwrap();
    assert_eq!(leer().unwrap(), Some(Nuevo::Archivos(rutas)));
}

#[test]
#[serial]
fn no_lee_lo_privado() {
    aislar();
    let texto = utf16("secreto");
    let t = (CF_UNICODETEXT as u32, texto.as_slice());
    poner(&[t]);
    assert_eq!(leer().unwrap(), Some(Nuevo::Texto("secreto".into())));
    for marca in ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"] {
        poner(&[t, (formato(marca), &[0])]);
        assert_eq!(leer().unwrap(), None, "{marca}");
    }
    let historial = formato("CanIncludeInClipboardHistory");
    poner(&[t, (historial, &0u32.to_le_bytes())]);
    assert_eq!(leer().unwrap(), None);
    poner(&[t, (historial, &1u32.to_le_bytes())]);
    assert!(leer().unwrap().is_some());
}

#[test]
#[serial]
fn lo_vacio_no_cuenta() {
    aislar();
    poner(&[]);
    assert_eq!(leer().unwrap(), None);
    poner(&[(CF_UNICODETEXT as u32, &utf16(" \r\n"))]);
    assert_eq!(leer().unwrap(), None);
}

#[test]
#[serial]
fn no_se_escucha_a_si_mismo() {
    aislar();
    let (tx, rx) = mpsc::channel();
    let escucha = escuchar(move |n| tx.send(n.unwrap()).unwrap()).unwrap();
    poner(&[(CF_UNICODETEXT as u32, &utf16("ajeno"))]);
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), Nuevo::Texto("ajeno".into()));
    escribir(&elemento(Tipo::Texto, "propio")).unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
    drop(escucha);
    poner(&[(CF_UNICODETEXT as u32, &utf16("ya no"))]);
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
#[serial]
fn espera_si_esta_ocupado() {
    aislar();
    poner(&[(CF_UNICODETEXT as u32, &utf16("al final"))]);
    let (tx, rx) = mpsc::channel();
    let h = std::thread::spawn(move || {
        aislar();
        unsafe {
            assert!(OpenClipboard(std::ptr::null_mut()) != 0);
            tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            CloseClipboard();
        }
    });
    rx.recv().unwrap();
    assert_eq!(leer().unwrap(), Some(Nuevo::Texto("al final".into())));
    h.join().unwrap();
}

/// Quien escucha no tiene prisa: puede esperar más que la ventana.
#[test]
#[serial]
fn la_escucha_insiste_si_tardan_en_soltarlo() {
    aislar();
    let (tx, rx) = mpsc::channel();
    let _escucha = escuchar(move |n| tx.send(n.unwrap()).unwrap()).unwrap();
    poner(&[(CF_UNICODETEXT as u32, &utf16("con paciencia"))]);
    unsafe {
        assert!(OpenClipboard(std::ptr::null_mut()) != 0);
        std::thread::sleep(Duration::from_millis(900));
        CloseClipboard();
    }
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), Nuevo::Texto("con paciencia".into()));
}

#[test]
#[serial]
fn lo_enorme_ni_se_lee() {
    aislar();
    poner(&[(CF_UNICODETEXT as u32, &utf16(&"a".repeat(6 * 1024 * 1024)))]);
    assert_eq!(leer().unwrap(), None);
    // Un HTML desmedido no impide guardar su texto.
    let html = vec![b'x'; 6 * 1024 * 1024];
    poner(&[(CF_UNICODETEXT as u32, &utf16("breve")), (formato("HTML Format"), &html)]);
    assert_eq!(leer().unwrap(), Some(Nuevo::Texto("breve".into())));
}

/// Muchos programas copian en varios pasos. Leer entre medias les haría fallar a ellos.
#[test]
#[serial]
fn deja_terminar_al_que_copia() {
    aislar();
    let (tx, rx) = mpsc::channel();
    let _escucha = escuchar(move |n| tx.send(n.unwrap()).unwrap()).unwrap();
    for paso in ["a", "a b", "a b c"] {
        poner(&[(CF_UNICODETEXT as u32, &utf16(paso))]);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), Nuevo::Texto("a b c".into()));
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "un solo aviso");
}

/// Lo capturado queda copiado y el primero, una sola vez, y lo que copió el usuario
/// mientras tanto sigue en la lista.
#[test]
#[serial]
fn lo_capturado_se_copia_y_se_registra_una_vez() {
    aislar();
    let d = tempfile::TempDir::new().unwrap();
    let (mut h, _) = Historial::abrir(d.path()).unwrap();
    let (tx, rx) = mpsc::channel();
    let _escucha = escuchar(move |n| tx.send(n.unwrap()).unwrap()).unwrap();
    poner(&[(CF_UNICODETEXT as u32, &utf16("lo del usuario"))]);
    let suyo = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    h.agregar(suyo, 1).unwrap();
    for ahora in [2, 3] {
        copiar("Lo que se oyó.", &mut h, ahora).unwrap();
    }
    assert!(rx.recv_timeout(Duration::from_millis(400)).is_err(), "no se registra otra vez");
    assert_eq!(leer().unwrap(), Some(Nuevo::Texto("Lo que se oyó.".into())));
    let lista = |h: &Historial| h.lista("", 9).unwrap().into_iter().map(|e| e.texto).collect::<Vec<_>>();
    assert_eq!(lista(&h), ["Lo que se oyó.", "lo del usuario"]);
    // Sin voz, todo queda como estaba.
    poner(&[(CF_UNICODETEXT as u32, &utf16("otra cosa"))]);
    copiar("  ", &mut h, 4).unwrap();
    assert_eq!(leer().unwrap(), Some(Nuevo::Texto("otra cosa".into())));
    assert_eq!(lista(&h).len(), 2);
}
