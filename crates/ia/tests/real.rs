//! Con los modelos de verdad y el programa de verdad. Necesitan `CALCO_MODELOS` (la carpeta)
//! y `CALCO_MUESTRAS` (con `voz.wav` y `captura.png`):
//! `cargo test -p calco-ia --release --test real -- --ignored --nocapture`

use std::{
    io::BufReader,
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::Instant,
};

use calco_nucleo::ia::{Paquete, Peticion, Respuesta, Transcriptor, Voz, enviar, recibir};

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
}

#[test]
#[ignore = "descarga modelos"]
fn a_bajar() {
    use Paquete::*;
    let paquetes = vec![Motor, Ocria, Whistle, Versor, Supertonic];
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

#[test]
#[ignore = "necesita los modelos"]
fn traduce() {
    let mut ia = Ia::abrir();
    let mut a = |t: &str| ia.texto(Peticion::Traducir { texto: t.into() }, &[]).to_lowercase();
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
fn transcribe_con_whistle() {
    let ruta = carpeta("CALCO_MUESTRAS").join("voz.wav");
    let mut ia = Ia::abrir();
    assert!(ia.texto(Peticion::Transcribir { ruta, con: Transcriptor::Whistle }, &[]).len() > 10);
    let no = Peticion::Transcribir { ruta: "C:/no/esta.mp3".into(), con: Transcriptor::Whistle };
    assert!(matches!(ia.pedir(no, &[]), Respuesta::Fallo(e) if e.contains("ya no está")));
}

#[test]
#[ignore = "necesita los modelos"]
fn transcribe_con_cohere() {
    let ruta = carpeta("CALCO_MUESTRAS").join("voz.wav");
    assert!(Ia::abrir().texto(Peticion::Transcribir { ruta, con: Transcriptor::Cohere }, &[]).len() > 10);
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
