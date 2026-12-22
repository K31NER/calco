use std::{io::Cursor, path::PathBuf, time::Instant};

use calco_nucleo::{Apertura, Historial, Nuevo, Tipo};
use tempfile::TempDir;

fn nuevo() -> (TempDir, Historial) {
    let d = TempDir::new().unwrap();
    let (h, a) = Historial::abrir(d.path()).unwrap();
    assert_eq!(a, Apertura::Normal);
    (d, h)
}

fn texto(t: &str) -> Nuevo {
    Nuevo::Texto(t.into())
}

fn imagen(color: u8) -> Nuevo {
    let mut png = Vec::new();
    let i = image::RgbaImage::from_pixel(300, 150, image::Rgba([color, 0, 0, 255]));
    i.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    Nuevo::Imagen { png, ancho: 300, alto: 150 }
}

fn textos(h: &Historial, busca: &str) -> Vec<String> {
    h.lista(busca, 100).unwrap().into_iter().map(|e| e.texto).collect()
}

#[test]
fn guarda_y_devuelve_cada_tipo() {
    let (d, mut h) = nuevo();
    h.agregar(texto("cargo test"), 1).unwrap();
    h.agregar(Nuevo::Html { html: "<b>á</b>".into(), texto: "á".into() }, 2).unwrap();
    h.agregar(imagen(9), 3).unwrap();
    h.agregar(Nuevo::Archivos(vec![PathBuf::from("C:/x/Nota de voz.m4a")]), 4).unwrap();
    drop(h);
    // Sigue ahí al volver a abrir.
    let (h, _) = Historial::abrir(d.path()).unwrap();
    let l = h.lista("", 10).unwrap();
    let tipos: Vec<_> = l.iter().map(|e| e.tipo).collect();
    assert_eq!(tipos, [Tipo::Audio, Tipo::Imagen, Tipo::Html, Tipo::Comando]);
    assert_eq!(l[0].rutas, [PathBuf::from("C:/x/Nota de voz.m4a")]);
    assert_eq!(l[1].medidas, Some((300, 150)));
    let mini = image::open(l[1].miniatura.as_ref().unwrap()).unwrap();
    assert_eq!((mini.width(), mini.height()), (148, 74));
    assert_eq!(h.elemento(l[2].id).unwrap().unwrap().html.as_deref(), Some("<b>á</b>"));
    assert_eq!(h.elemento(999).unwrap(), None);
    assert_eq!(h.lista("nota de voz", 10).unwrap().len(), 1);
}

#[test]
fn copiar_dos_veces_no_duplica() {
    let (_d, mut h) = nuevo();
    let a = h.agregar(texto("uno"), 1).unwrap().unwrap();
    let i = h.agregar(imagen(1), 2).unwrap().unwrap();
    h.agregar(texto("dos"), 3).unwrap();
    assert_eq!(h.agregar(texto("uno"), 4).unwrap(), Some(a));
    assert_eq!(h.agregar(imagen(1), 5).unwrap(), Some(i));
    let l = h.lista("", 10).unwrap();
    assert_eq!(l.iter().map(|e| (e.id, e.copiado)).collect::<Vec<_>>()[..2], [(i, 5), (a, 4)]);
    assert_eq!(l.len(), 3);
}

#[test]
fn lo_que_no_cabe_no_se_guarda() {
    let (_d, mut h) = nuevo();
    assert_eq!(h.agregar(texto(&"a".repeat(5 * 1024 * 1024 + 1)), 1).unwrap(), None);
    assert!(h.lista("", 10).unwrap().is_empty());
}

#[test]
fn la_lista_recorta_y_el_elemento_no() {
    let (_d, mut h) = nuevo();
    let largo = "ñ".repeat(50_000);
    let id = h.agregar(texto(&largo), 1).unwrap().unwrap();
    assert_eq!(h.lista("", 10).unwrap()[0].texto.chars().count(), 2000);
    assert_eq!(h.elemento(id).unwrap().unwrap().texto, largo);
}

#[test]
fn los_fijados_van_primero() {
    let (_d, mut h) = nuevo();
    let ids: Vec<i64> = (1..=4).map(|i| h.agregar(texto(&format!("t{i}")), i).unwrap().unwrap()).collect();
    h.fijar(ids[0], true).unwrap();
    h.fijar(ids[1], true).unwrap();
    assert_eq!(textos(&h, ""), ["t2", "t1", "t4", "t3"]);
    h.fijar(ids[1], false).unwrap();
    assert_eq!(textos(&h, ""), ["t1", "t4", "t3", "t2"]);
}

#[test]
fn busca_sin_tildes_ni_mayusculas() {
    let (_d, mut h) = nuevo();
    h.agregar(texto("La Reunión es HOY"), 1).unwrap();
    h.agregar(texto("subió 100% ayer"), 2).unwrap();
    h.agregar(texto("subió 1000 ayer"), 3).unwrap();
    assert_eq!(textos(&h, "reunion"), ["La Reunión es HOY"]);
    assert_eq!(textos(&h, "  REUNIÓN "), ["La Reunión es HOY"]);
    assert_eq!(textos(&h, "100%"), ["subió 100% ayer"]);
    assert_eq!(textos(&h, "_"), Vec::<String>::new());
}

#[test]
fn borrar_una_imagen_borra_sus_archivos() {
    let (_d, mut h) = nuevo();
    let id = h.agregar(imagen(1), 1).unwrap().unwrap();
    let e = h.elemento(id).unwrap().unwrap();
    let (png, mini) = (e.imagen.unwrap(), e.miniatura.unwrap());
    assert!(png.exists() && mini.exists());
    h.borrar(id).unwrap();
    assert!(!png.exists() && !mini.exists());
    assert_eq!(h.elemento(id).unwrap(), None);
}

#[test]
fn borrar_antes_de_respeta_fijados() {
    let (_d, mut h) = nuevo();
    let id = h.agregar(texto("viejo fijado"), 1).unwrap().unwrap();
    h.fijar(id, true).unwrap();
    h.agregar(texto("viejo"), 2).unwrap();
    h.agregar(texto("justo"), 10).unwrap();
    assert_eq!(h.borrar_antes_de(10).unwrap(), 1);
    assert_eq!(textos(&h, ""), ["viejo fijado", "justo"]);
}

#[test]
fn vaciar_respeta_fijados() {
    let (_d, mut h) = nuevo();
    let id = h.agregar(texto("fijado"), 1).unwrap().unwrap();
    h.fijar(id, true).unwrap();
    let img = h.agregar(imagen(1), 2).unwrap().unwrap();
    let png = h.elemento(img).unwrap().unwrap().imagen.unwrap();
    assert_eq!(h.vaciar().unwrap(), 1);
    assert_eq!(textos(&h, ""), ["fijado"]);
    assert!(!png.exists());
}

/// Una contraseña borrada a mano no debe poder leerse en el disco.
#[test]
fn lo_borrado_no_queda_en_el_disco() {
    let (d, mut h) = nuevo();
    let id = h.agregar(texto("clave-secreta-1234"), 1).unwrap().unwrap();
    h.borrar(id).unwrap();
    for f in ["calco.db", "calco.db-wal"] {
        let b = std::fs::read(d.path().join(f)).unwrap_or_default();
        assert!(!b.windows(18).any(|v| v == b"clave-secreta-1234"), "sigue en {f}");
    }
}

#[test]
fn una_base_danada_se_aparta() {
    let d = TempDir::new().unwrap();
    let basura = b"esto no es una base de datos ".repeat(200);
    std::fs::write(d.path().join("calco.db"), &basura).unwrap();
    let (mut h, a) = Historial::abrir(d.path()).unwrap();
    let Apertura::Recuperada { apartada } = a else { panic!("{a:?}") };
    assert_eq!(std::fs::read(&apartada).unwrap(), basura);
    h.agregar(texto("sigue"), 1).unwrap();
    assert_eq!(textos(&h, ""), ["sigue"]);
}

/// Un fallo de disco rara vez da en la cabecera: suele tocar las páginas de datos.
#[test]
fn una_base_danada_por_dentro_se_aparta() {
    const PAGINA: usize = 4096;
    let (d, mut h) = nuevo();
    for i in 0..300 {
        h.agregar(texto(&format!("{i} {}", "relleno ".repeat(60))), i).unwrap();
    }
    drop(h);
    let base = d.path().join("calco.db");
    let mut b = std::fs::read(&base).unwrap();
    let mitad = b.len() / PAGINA / 2 * PAGINA;
    b[mitad..mitad + PAGINA].fill(0xAB);
    std::fs::write(&base, &b).unwrap();

    let (mut h, a) = Historial::abrir(d.path()).unwrap();
    let Apertura::Recuperada { apartada } = a else { panic!("{a:?}") };
    assert_eq!(std::fs::read(&apartada).unwrap(), b, "la dañada se conserva tal cual");
    h.agregar(texto("sigue"), 1).unwrap();
    assert_eq!(h.borrar_antes_de(2).unwrap(), 1);
}

/// `cargo test --release -p calco-nucleo -- --ignored`
#[test]
#[ignore = "medición: ejecutar con --release"]
fn abre_rapido_con_5000() {
    let (d, mut h) = nuevo();
    for i in 0..5000 {
        h.agregar(texto(&format!("{i} {}", "docker compose up en el servidor de producción ".repeat(80))), i).unwrap();
    }
    drop(h);
    let mb = std::fs::metadata(d.path().join("calco.db")).unwrap().len() / 1_000_000;
    let t = Instant::now();
    Historial::abrir(d.path()).unwrap();
    println!("abrir una base de {mb} MB: {:?}", t.elapsed());
}

#[test]
fn una_base_bloqueada_no_se_aparta() {
    let (d, mut h) = nuevo();
    h.agregar(texto("importante"), 1).unwrap();
    drop(h);
    let otra = rusqlite::Connection::open(d.path().join("calco.db")).unwrap();
    otra.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(Historial::abrir(d.path()).is_err());
    otra.execute_batch("ROLLBACK").unwrap();
    drop(otra);
    let (h, a) = Historial::abrir(d.path()).unwrap();
    assert_eq!(a, Apertura::Normal);
    assert_eq!(textos(&h, ""), ["importante"]);
}

/// `cargo test --release -p calco-nucleo -- --ignored`
#[test]
#[ignore = "medición: ejecutar con --release"]
fn busca_rapido_entre_5000() {
    let (_d, mut h) = nuevo();
    for i in 0..5000 {
        h.agregar(texto(&format!("{i} {}", "docker compose up en el servidor de producción ".repeat(20))), i).unwrap();
    }
    h.agregar(texto("la aguja"), 0).unwrap();
    let t = Instant::now();
    assert_eq!(h.lista("aguja", 200).unwrap().len(), 1);
    let sin = t.elapsed();
    let t = Instant::now();
    assert_eq!(h.lista("produccion", 200).unwrap().len(), 200);
    println!("una coincidencia {sin:?}, 200 coincidencias {:?}", t.elapsed());
    assert!(sin.as_millis() < 50 && t.elapsed().as_millis() < 50);
}

#[test]
fn los_resultados_duran_lo_que_su_elemento() {
    let d = TempDir::new().unwrap();
    {
        let (mut h, _) = Historial::abrir(d.path()).unwrap();
        let a = h.agregar(Nuevo::Texto("Good morning".into()), 1).unwrap().unwrap();
        assert_eq!(h.resultado(a, "traducir").unwrap(), None);
        h.guardar_resultado(a, "traducir", "Hola").unwrap();
        h.guardar_resultado(a, "traducir", "Buenos días").unwrap();
        assert_eq!(h.resultado(a, "traducir").unwrap().as_deref(), Some("Buenos días"));
        assert_eq!(h.resultado(a, "otra cosa").unwrap(), None);
        h.borrar(a).unwrap();
        assert_eq!(h.resultado(a, "traducir").unwrap(), None);
        // Mientras se traducía, el elemento pudo borrarse: no es un error.
        h.guardar_resultado(a, "traducir", "tarde").unwrap();
        // Un elemento nuevo puede heredar el número del borrado, pero no sus resultados.
        let b = h.agregar(Nuevo::Texto("Otro".into()), 2).unwrap().unwrap();
        assert_eq!(h.resultado(b, "traducir").unwrap(), None);
        h.guardar_resultado(b, "traducir", "Other").unwrap();
    }
    let (h, _) = Historial::abrir(d.path()).unwrap();
    let id = h.lista("", 1).unwrap()[0].id;
    assert_eq!(h.resultado(id, "traducir").unwrap().as_deref(), Some("Other"));
}

#[test]
fn un_archivo_de_imagen_tiene_miniatura_y_sigue_siendo_archivo() {
    let (d, mut h) = nuevo();
    let foto = d.path().join("Foto ñ.JPG");
    image::RgbImage::new(300, 150).save_with_format(&foto, image::ImageFormat::Jpeg).unwrap();
    let rota = d.path().join("rota.png");
    std::fs::write(&rota, "nada").unwrap();
    let a = h.agregar(Nuevo::Archivos(vec![foto.clone()]), 1).unwrap().unwrap();
    let b = h.agregar(Nuevo::Archivos(vec![rota.clone()]), 2).unwrap().unwrap();
    let c = h.agregar(Nuevo::Archivos(vec![foto.clone(), rota]), 3).unwrap().unwrap();
    let de = |h: &Historial, id| h.elemento(id).unwrap().unwrap();
    let e = de(&h, a);
    assert_eq!((e.tipo, e.texto.as_str(), e.medidas), (Tipo::Archivo, "Foto ñ.JPG", Some((300, 150))));
    assert_eq!((&e.rutas[..], e.imagen), (&[foto.clone()][..], None), "se pega como archivo");
    let mini = e.miniatura.unwrap();
    assert_eq!(image::open(&mini).unwrap().width(), 148);
    assert!(de(&h, b).miniatura.is_none() && de(&h, c).miniatura.is_none());

    // Si cambió desde la otra vez, la miniatura también.
    image::RgbImage::new(100, 100).save_with_format(&foto, image::ImageFormat::Jpeg).unwrap();
    assert_eq!(h.agregar(Nuevo::Archivos(vec![foto.clone()]), 4).unwrap(), Some(a));
    assert_eq!(de(&h, a).medidas, Some((100, 100)));
    assert_eq!(image::open(&mini).unwrap().width(), 100);

    h.borrar(a).unwrap();
    assert!(!mini.exists() && foto.exists(), "el original no se toca");
}
