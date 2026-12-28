//! Con los modelos de verdad y el programa de verdad. Necesitan `CALCO_MODELOS` (la carpeta)
//! y `CALCO_MUESTRAS` (con `voz.wav` y `captura.png`):
//! `cargo test -p calco-ia --release --test real -- --ignored --nocapture`

use std::{
    io::BufReader,
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::Instant,
};

use calco_nucleo::{
    ia::{Paquete, Peticion, Respuesta, Transcriptor, Voz, enviar, recibir},
    idiomas::paquete_de,
};

struct Ia(Child, ChildStdin, BufReader<ChildStdout>);

impl Drop for Ia {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

fn carpeta(v: &str) -> PathBuf {
    std::env::var_os(v).unwrap_or_else(|| panic!("falta {v}")).into()
}

impl Ia {
    fn abrir() -> Ia {
        let mut c = Command::new(env!("CARGO_BIN_EXE_calco-ia"))
            .arg(carpeta("CALCO_MODELOS"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (a, de) = (c.stdin.take().unwrap(), BufReader::new(c.stdout.take().unwrap()));
        Ia(c, a, de)
    }

    fn pedir(&mut self, p: Peticion, adjunto: &[u8]) -> Respuesta {
        let t = Instant::now();
        enviar(&mut self.1, &p, adjunto).unwrap();
        let mut avances = 0;
        loop {
            match recibir(&mut self.2).unwrap().expect("se cerró").0 {
                Respuesta::Avance(_) => avances += 1,
                r => {
                    println!("{:?}, {avances} avances: {r:?}", t.elapsed());
                    return r;
                }
            }
        }
    }

    fn texto(&mut self, p: Peticion, adjunto: &[u8]) -> String {
        match self.pedir(p, adjunto) {
            Respuesta::Texto(t) => t,
            r => panic!("{r:?}"),
        }
    }

    /// Lo traducido, de qué idioma y a cuál.
    fn traducir(&mut self, t: &str, de: Option<&str>, a: Option<&str>) -> (String, String, String) {
        let p = Peticion::Traducir { texto: t.into(), de: de.map(Into::into), a: a.map(Into::into) };
        match self.pedir(p, &[]) {
            Respuesta::Traducido { texto, de, a } => (texto, de, a),
            r => panic!("{r:?}"),
        }
    }
}

#[test]
#[ignore = "descarga modelos"]
fn a_bajar() {
    use Paquete::*;
    let paquetes = vec![Motor, Ocria, Whistle, Versor, Supertonic, Fondo, TinyComun, paquete_de("es").unwrap()];
    assert_eq!(Ia::abrir().pedir(Peticion::Bajar { paquetes: paquetes.clone() }, &[]), Respuesta::Hecho);
    assert!(paquetes.iter().all(|p| p.faltan(&carpeta("CALCO_MODELOS")).is_empty()));
}

#[test]
#[ignore = "necesita los modelos"]
fn saca_texto() {
    let png = std::fs::read(carpeta("CALCO_MUESTRAS").join("captura.png")).unwrap();
    let mut ia = Ia::abrir();
    for _ in 0..2 {
        assert!(ia.texto(Peticion::SacarTexto, &png).to_lowercase().contains("docker compose up"));
    }
    assert!(matches!(ia.pedir(Peticion::SacarTexto, b"no soy png"), Respuesta::Fallo(_)));
}

/// Además necesita `gato.jpg` y `logo.jpg` en las muestras.
#[test]
#[ignore = "necesita los modelos"]
fn quita_el_fondo() {
    let (d, m) = (tempfile::TempDir::new().unwrap(), carpeta("CALCO_MUESTRAS"));
    let mut ia = Ia::abrir();
    let mut sin = |n: &str| {
        let p = Peticion::QuitarFondo { carpeta: d.path().join("nueva"), nombre: "sin fondo".into() };
        let r = PathBuf::from(ia.texto(p, &std::fs::read(m.join(n)).unwrap()));
        if let Some(a) = std::env::var_os("CALCO_SALIDA") {
            std::fs::copy(&r, PathBuf::from(a).join(n).with_extension("png")).unwrap();
        }
        (image::open(&r).unwrap().into_rgba8(), r)
    };
    let (gato, r) = sin("gato.jpg");
    let en = |i: &image::RgbaImage, x: f32, y: f32| {
        i.get_pixel((i.width() as f32 * x) as u32, (i.height() as f32 * y) as u32).0[3]
    };
    assert!(en(&gato, 0.5, 0.5) > 240 && en(&gato, 0.95, 0.9) < 15);
    let (logo, otra) = sin("logo.jpg");
    assert!(en(&logo, 0.12, 0.5) > 240 && en(&logo, 0.02, 0.02) == 0 && r != otra);
    let p = Peticion::QuitarFondo { carpeta: d.path().into(), nombre: "x".into() };
    assert!(matches!(ia.pedir(p, &std::fs::read(&r).unwrap()), Respuesta::Fallo(e) if e.contains("transparente")));
}

#[test]
#[ignore = "necesita los modelos"]
fn traduce() {
    let mut ia = Ia::abrir();
    let mut a = |t: &str| ia.traducir(t, None, None).0.to_lowercase();
    assert!(a("The meeting has been moved to Thursday at ten in the morning.").contains("jueves"));
    assert!(a("La reunión con el equipo es el jueves a las diez.").contains("thursday"));
    assert!(a("See you tomorrow!").contains("mañana"));
    assert_eq!(a("Save changes"), "guarda cambios");
    let varios = a("Shopping list:\n- Two bottles of milk\n- Bread\n\nThank you. See you tomorrow!");
    assert_eq!(varios.lines().count(), 5);
    assert!(varios.lines().nth(1).unwrap().starts_with("- ") && varios.contains("mañana"), "{varios}");
}

#[test]
#[ignore = "necesita los modelos"]
fn traduce_entre_los_diez_idiomas() {
    let mut ia = Ia::abrir();
    let mut pide = |t: &str, de: Option<&str>, a: Option<&str>| ia.traducir(t, de, a);
    let es = "La reunión con el equipo es el jueves a las diez.";
    for (a, dice) in [
        ("en", "thursday"),
        ("de", "donnerstag"),
        ("fr", "jeudi"),
        ("el", "πέμπτη"),
        ("it", "giovedì"),
        ("nl", "donderdag"),
        ("pl", "czwartek"),
        ("pt", "quinta"),
        ("ro", "joi"),
    ] {
        let (t, de, hacia) = pide(es, None, Some(a));
        assert_eq!((de.as_str(), hacia.as_str()), ("es", a));
        assert!(t.to_lowercase().contains(dice), "{a}: {t}");
    }
    let fr = "La réunion avec l'équipe a été déplacée à jeudi matin, merci de votre patience.";
    let (t, de, a) = pide(fr, None, Some("de"));
    assert!((de.as_str(), a.as_str()) == ("fr", "de") && t.to_lowercase().contains("donnerstag"), "{t}");
    // Ya está en el idioma pedido, y sin pedir ninguno: al español.
    assert_eq!(pide(fr, None, Some("fr")).2, "es");
    assert_eq!(pide(fr, None, None).2, "es");
    // Una frase corta puede tomarse por otro idioma; decir de cuál es lo arregla.
    let corta = "La réunion est jeudi.";
    assert_ne!(pide(corta, None, None).1, "fr");
    let (t, de, _) = pide(corta, Some("fr"), None);
    assert!(de == "fr" && t.to_lowercase().contains("jueves"), "{t}");
    let p = Peticion::Traducir { texto: "x".into(), de: Some("xx".into()), a: None };
    assert!(matches!(ia.pedir(p, &[]), Respuesta::Fallo(_)));
}

#[test]
#[ignore = "necesita los modelos"]
fn tiny_transcribe_en_espanol() {
    let ruta = carpeta("CALCO_MUESTRAS").join("voz.wav");
    let p = |ruta: &PathBuf, i: &str| Peticion::Transcribir {
        ruta: ruta.clone(),
        con: Transcriptor::Tiny,
        idioma: Some(i.into()),
    };
    let mut ia = Ia::abrir();
    let uno = ia.texto(p(&ruta, "es"), &[]);
    assert!(uno.len() > 10);
    assert_eq!(ia.texto(p(&ruta, "es"), &[]), uno, "dos veces, lo mismo");
    // Otro idioma del mismo paquete, y uno que no está descargado o no existe.
    assert!(!matches!(ia.pedir(p(&ruta, "pt"), &[]), Respuesta::Fallo(e) if e.contains("falta")));
    assert!(matches!(ia.pedir(p(&ruta, "xx"), &[]), Respuesta::Fallo(_)));
    let callado = carpeta("CALCO_MUESTRAS").join("silencio.wav");
    assert!(matches!(ia.pedir(p(&callado, "es"), &[]), Respuesta::Fallo(e) if e.contains("ninguna voz")));
}

#[test]
#[ignore = "necesita los modelos"]
fn transcribe_con_whistle() {
    let ruta = carpeta("CALCO_MUESTRAS").join("voz.wav");
    let mut ia = Ia::abrir();
    assert!(ia.texto(Peticion::Transcribir { ruta, con: Transcriptor::Whistle, idioma: None }, &[]).len() > 10);
    let no = Peticion::Transcribir { ruta: "C:/no/esta.mp3".into(), con: Transcriptor::Whistle, idioma: None };
    assert!(matches!(ia.pedir(no, &[]), Respuesta::Fallo(e) if e.contains("ya no está")));
}

#[test]
#[ignore = "necesita los modelos"]
fn transcribe_con_cohere() {
    let ruta = carpeta("CALCO_MUESTRAS").join("voz.wav");
    assert!(Ia::abrir().texto(Peticion::Transcribir { ruta, con: Transcriptor::Cohere, idioma: None }, &[]).len() > 10);
}

#[test]
#[ignore = "suena"]
fn lee_en_voz_alta() {
    let mut ia = Ia::abrir();
    for con in [Voz::Windows, Voz::Supertonic] {
        let texto = "Hola. Esta es la voz de Calco.".into();
        assert_eq!(ia.pedir(Peticion::Escuchar { texto, con }, &[]), Respuesta::Hecho);
    }
}

/// Graba lo que suene en el PC, sea lo que sea, sin enseñarlo.
#[test]
#[ignore = "necesita los modelos y graba el PC"]
fn una_captura_se_pausa_y_se_para() {
    use calco_nucleo::{captura::Escucha, ia::Captura};
    let mut ia = Ia::abrir();
    let c = |tope_s| {
        Peticion::Capturar(Captura { escucha: Escucha::Pc, con: Transcriptor::Tiny, idioma: Some("es".into()), tope_s })
    };
    let mut hasta_el_final = |ordenes: &[(u64, Peticion)], p: Peticion| {
        let t = Instant::now();
        enviar(&mut ia.1, &p, &[]).unwrap();
        assert_eq!(recibir::<Respuesta>(&mut ia.2).unwrap().unwrap().0, Respuesta::Grabando);
        println!("grabando a los {:?}", t.elapsed());
        for (ms, o) in ordenes {
            std::thread::sleep(std::time::Duration::from_millis(*ms));
            enviar(&mut ia.1, o, &[]).unwrap();
        }
        let parado = Instant::now();
        loop {
            match recibir::<Respuesta>(&mut ia.2).unwrap().unwrap().0 {
                Respuesta::Oido(_) => {}
                r => {
                    assert_eq!(r, Respuesta::Hecho);
                    println!("acabó {:?} después de la última orden", parado.elapsed());
                    return t.elapsed().as_secs_f32();
                }
            }
        }
    };
    // En el primer instante y dos veces.
    hasta_el_final(&[(0, Peticion::Parar), (0, Peticion::Parar)], c(None));
    hasta_el_final(&[(700, Peticion::Pausar), (700, Peticion::Reanudar), (700, Peticion::Parar)], c(None));
    let s = hasta_el_final(&[], c(Some(2)));
    assert!((1.8..6.0).contains(&s), "el tope: {s}");
}
