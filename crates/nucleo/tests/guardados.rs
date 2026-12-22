use std::fs;

use calco_nucleo::{Apertura, Guardados};
use tempfile::TempDir;

const DIA: i64 = 24 * 60 * 60 * 1000;

fn nuevo() -> (TempDir, Guardados) {
    let d = TempDir::new().unwrap();
    let (g, a) = Guardados::abrir(d.path()).unwrap();
    assert_eq!(a, Apertura::Normal);
    (d, g)
}

fn otra_vez(d: &TempDir) -> Guardados {
    Guardados::abrir(d.path()).unwrap().0
}

#[test]
fn carpetas_y_textos_sobreviven_al_cierre() {
    let (d, mut g) = nuevo();
    let dev = g.crear_carpeta(None, " Dev ", 4, "terminal").unwrap();
    let docker = g.crear_carpeta(Some(dev), "Docker", 3, "docker").unwrap();
    let t = g.poner_texto(docker, "Ver registros", "docker compose logs -f\n").unwrap();
    g.poner_texto(docker, "", "docker system df\nsegunda línea").unwrap();
    let g = otra_vez(&d);
    assert_eq!(g.raiz()[0].nombre, "Dev");
    let c = g.carpeta(docker).unwrap();
    assert_eq!((c.color, c.icono.as_str()), (3, "docker"));
    assert_eq!(g.texto(t).unwrap().0.contenido, "docker compose logs -f\n");
    // Sin título se usa la primera línea.
    let nombres: Vec<_> = c.textos.iter().map(|t| t.nombre()).collect();
    assert_eq!(nombres, ["Ver registros", "docker system df"]);
    assert_eq!(g.ruta(docker), ["Dev", "Docker"]);
    assert_eq!(g.ultima(), Some(docker), "recuerda dónde se guardó lo último");
}

#[test]
fn hasta_tres_niveles_y_con_nombre() {
    let (_d, mut g) = nuevo();
    let a = g.crear_carpeta(None, "a", 0, "folder").unwrap();
    let b = g.crear_carpeta(Some(a), "b", 0, "folder").unwrap();
    let c = g.crear_carpeta(Some(b), "c", 0, "folder").unwrap();
    assert!(g.crear_carpeta(Some(c), "d", 0, "folder").is_err());
    assert!(g.admite_carpetas(Some(b)) && !g.admite_carpetas(Some(c)) && g.admite_carpetas(None));
    assert!(g.crear_carpeta(None, "  ", 0, "folder").is_err());
    assert!(g.poner_texto(a, "título", " \n ").is_err(), "un texto vacío no sirve");
    assert!(g.poner_texto(999, "", "x").is_err());
}

#[test]
fn se_editan_mueven_y_borran() {
    let (d, mut g) = nuevo();
    let a = g.crear_carpeta(None, "a", 0, "folder").unwrap();
    let b = g.crear_carpeta(None, "b", 0, "folder").unwrap();
    let hija = g.crear_carpeta(Some(a), "hija", 0, "folder").unwrap();
    let t = g.poner_texto(a, "uno", "1").unwrap();
    g.poner_texto(hija, "dos", "2").unwrap();
    assert_eq!(g.cuantos(a), 2, "cuenta también las subcarpetas");

    g.editar_carpeta(b, "B2", 5, "star").unwrap();
    g.editar_texto(t, "uno bis", "1b").unwrap();
    g.mover_texto(t, b).unwrap();
    assert!(g.mover_texto(t, 999).is_err());
    let g2 = otra_vez(&d);
    let (texto, donde) = g2.texto(t).unwrap();
    assert_eq!((texto.titulo.as_str(), texto.contenido.as_str(), donde), ("uno bis", "1b", b));
    assert_eq!(g2.carpeta(b).unwrap().icono, "star");

    g.borrar_texto(t).unwrap();
    g.borrar_carpeta(a).unwrap();
    let mut g = otra_vez(&d);
    assert!(g.texto(t).is_none() && g.carpeta(hija).is_none());
    // Los números no se reutilizan: un aviso atrasado no debe tocar otra cosa.
    assert!(g.crear_carpeta(None, "c", 0, "folder").unwrap() > t);
}

#[test]
fn busca_en_todo_sin_tildes() {
    let (_d, mut g) = nuevo();
    let dev = g.crear_carpeta(None, "Dev", 0, "code").unwrap();
    let docker = g.crear_carpeta(Some(dev), "Docker", 0, "docker").unwrap();
    g.poner_texto(docker, "Ver registros", "compose logs").unwrap();
    g.poner_texto(dev, "Compilación", "cargo build").unwrap();
    let hallar = |q: &str| g.buscar(q).iter().map(|h| h.0.titulo.clone()).collect::<Vec<_>>();
    assert_eq!(hallar("compilacion"), ["Compilación"]);
    assert_eq!(hallar("docker REGISTROS"), ["Ver registros"], "carpeta y título a la vez");
    assert_eq!(hallar("logs"), ["Ver registros"]);
    assert!(hallar("nada").is_empty());
    assert_eq!(g.buscar("logs")[0].1, docker);
}

#[test]
fn una_copia_al_dia_y_solo_las_siete_ultimas() {
    let (d, mut g) = nuevo();
    let c = g.crear_carpeta(None, "a", 0, "folder").unwrap();
    for dia in 0..10 {
        g.poner_texto(c, "", &format!("día {dia}")).unwrap();
        g.copia_del_dia(dia * DIA).unwrap();
        g.copia_del_dia(dia * DIA + 1000).unwrap();
    }
    let mut copias: Vec<_> =
        fs::read_dir(d.path().join("copias")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    copias.sort();
    assert_eq!(copias.len(), 7);
    assert_eq!((copias[0].as_str(), copias[6].as_str()), ("guardados-1970-01-04.json", "guardados-1970-01-10.json"));
}

#[test]
fn si_se_dana_vuelve_la_ultima_copia_buena() {
    let (d, mut g) = nuevo();
    let c = g.crear_carpeta(None, "importante", 0, "folder").unwrap();
    g.poner_texto(c, "", "no perder").unwrap();
    g.copia_del_dia(0).unwrap();
    fs::write(d.path().join("copias/guardados-1971-01-01.json"), "rota").unwrap();
    fs::write(d.path().join("guardados.json"), "{a medias").unwrap();
    let (g, a) = Guardados::abrir(d.path()).unwrap();
    let Apertura::Recuperada { apartada } = a else { panic!("{a:?}") };
    assert_eq!(fs::read_to_string(apartada).unwrap(), "{a medias");
    assert_eq!(g.carpeta(c).unwrap().textos[0].contenido, "no perder");
    drop(g);
    assert_eq!(otra_vez(&d).cuantos(c), 1, "lo recuperado queda guardado");
}

#[test]
fn si_no_se_puede_escribir_no_finge() {
    let (d, mut g) = nuevo();
    let c = g.crear_carpeta(None, "a", 0, "folder").unwrap();
    // Una carpeta con el nombre del temporal impide escribir.
    fs::create_dir(d.path().join("guardados.json.nuevo")).unwrap();
    assert!(g.poner_texto(c, "", "x").is_err());
    assert_eq!(g.cuantos(c), 0, "lo que se ve es lo que hay en el disco");
}

#[test]
fn crea_su_carpeta_si_falta() {
    let d = TempDir::new().unwrap();
    let (mut g, _) = Guardados::abrir(&d.path().join("aún/no")).unwrap();
    assert!(g.crear_carpeta(None, "a", 0, "folder").is_ok());
}
