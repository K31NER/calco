//! Trae una imagen o un audio de la web, cuando el usuario lo pide.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use calco_nucleo::reconocer;

use crate::descarga::{Limpiar, agente};

/// Lo máximo que se descarga.
pub const TOPE: u64 = 200 << 20;

pub fn traer(url: &str, carpeta: &Path, tope: u64, avance: &mut dyn FnMut(f32)) -> Result<PathBuf> {
    let url = url.trim();
    let r = agente()
        .get(url)
        .header("User-Agent", "Calco")
        // Sin AVIF: muchos sitios lo mandan si no se les dice qué se sabe abrir.
        .header("Accept", "image/png,image/jpeg,image/webp,image/gif,image/bmp,audio/*;q=0.9,*/*;q=0.1")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404 | 410) => anyhow!("Eso ya no está en la web"),
            ureq::Error::StatusCode(n @ (401 | 403 | 429)) => anyhow!("Ese sitio no deja descargarlo ({n})"),
            ureq::Error::StatusCode(n) => anyhow!("Ese sitio respondió con un error ({n})"),
            _ => anyhow!("No se pudo conectar. ¿Hay conexión a internet?"),
        })?;
    let total = r.body().content_length();
    let grande = || format!("Es demasiado grande: el máximo son {} MB", tope >> 20);
    ensure!(total.is_none_or(|n| n <= tope), grande());

    // Primero a un archivo provisional: si se cancela, en la carpeta del usuario no queda nada.
    let parte =
        std::env::temp_dir().join(format!("calco-traer-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _borrar = Limpiar(parte.clone());
    let mut f = File::options().read(true).write(true).create(true).truncate(true).open(&parte)?;
    let (mut de, mut n, mut buf) = (r.into_body().into_reader(), 0u64, vec![0; 1 << 17]);
    loop {
        let leido = de.read(&mut buf).context("Se cortó la descarga")?;
        if leido == 0 {
            break;
        }
        n += leido as u64;
        if n > tope {
            bail!(grande());
        }
        f.write_all(&buf[..leido]).context("No se pudo guardar. ¿Hay espacio en el disco?")?;
        if let Some(t) = total.filter(|t| *t > 0) {
            avance((n as f64 / t as f64).min(1.0) as f32);
        }
    }
    // Lo que dice la dirección no es de fiar: manda el contenido.
    let mut inicio = Vec::new();
    f.seek(SeekFrom::Start(0))?;
    Read::by_ref(&mut f).take(16).read_to_end(&mut inicio)?;
    let (_, extension) =
        reconocer(&inicio).context("Esa dirección no lleva a una imagen ni a un audio que Calco sepa abrir")?;
    f.seek(SeekFrom::Start(0))?;

    let (ruta, mut a) = sin_pisar(carpeta, &nombre(url), extension)?;
    if let Err(e) = std::io::copy(&mut f, &mut a) {
        drop(a);
        let _ = fs::remove_file(&ruta);
        return Err(e).context("No se pudo guardar. ¿Hay espacio en el disco?");
    }
    Ok(ruta)
}

/// Un archivo nuevo en la carpeta. Si el nombre está cogido, con un número detrás.
pub fn sin_pisar(carpeta: &Path, nombre: &str, extension: &str) -> Result<(PathBuf, File)> {
    fs::create_dir_all(carpeta).with_context(|| format!("No se pudo crear {}", carpeta.display()))?;
    for i in 1.. {
        let ruta =
            carpeta.join(if i == 1 { format!("{nombre}.{extension}") } else { format!("{nombre} ({i}).{extension}") });
        match File::create_new(&ruta) {
            Ok(a) => return Ok((ruta, a)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).with_context(|| format!("No se pudo guardar en {}", carpeta.display())),
        }
    }
    unreachable!()
}

/// Un nombre de archivo válido, sin extensión, sacado de la dirección.
fn nombre(url: &str) -> String {
    let ruta = url.split(['?', '#']).next().unwrap_or("");
    let ruta = ruta.split_once("://").map_or(ruta, |(_, r)| r);
    let ultimo = ruta.split_once('/').map_or("", |(_, r)| r).rsplit('/').next().unwrap_or("");
    let limpio: String = sin_porcentajes(ultimo)
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c })
        .collect();
    let base = limpio.rsplit_once('.').map_or(limpio.as_str(), |(b, _)| b);
    let corto: String = base.trim_matches(['.', ' ']).chars().take(80).collect();
    let corto = corto.trim_end_matches(['.', ' ']);
    // Windows se guarda estos nombres.
    let m = corto.to_ascii_uppercase();
    let reservado = ["CON", "PRN", "AUX", "NUL"].contains(&m.as_str())
        || (m.len() == 4 && (m.starts_with("COM") || m.starts_with("LPT")));
    match corto {
        "" => "De la web".into(),
        _ if reservado => format!("{corto}_"),
        _ => corto.into(),
    }
}

/// «%20» y parecidos, como letras. Lo que no se entienda queda igual.
fn sin_porcentajes(t: &str) -> String {
    let (b, mut v, mut i) = (t.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        let hex = |j: usize| b.get(j).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(x), Some(y)) => {
                v.push((x * 16 + y) as u8);
                i += 3;
            }
            (c, ..) => {
                v.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&v).into_owned()
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    use tempfile::TempDir;

    use super::*;

    /// Un servidor que responde siempre lo mismo. Devuelve su dirección.
    fn servidor(estado: &str, cuerpo: &[u8], con_medida: bool) -> String {
        let s = TcpListener::bind("127.0.0.1:0").unwrap();
        let donde = format!("http://{}", s.local_addr().unwrap());
        let medida = if con_medida { format!("Content-Length: {}\r\n", cuerpo.len()) } else { String::new() };
        let mut r = format!("HTTP/1.1 {estado}\r\n{medida}Connection: close\r\n\r\n").into_bytes();
        r.extend(cuerpo);
        thread::spawn(move || {
            for c in s.incoming() {
                let mut c = c.unwrap();
                let _ = c.read(&mut [0; 4096]);
                let _ = c.write_all(&r);
            }
        });
        donde
    }

    fn png(relleno: usize) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        v.resize(v.len() + relleno, 7);
        v
    }

    #[test]
    fn lo_guarda_con_su_nombre_y_su_extension_de_verdad() {
        let d = TempDir::new().unwrap();
        let salida = d.path().join("Calco");
        let datos = png(300_000);
        for con_medida in [true, false] {
            let s = servidor("200 OK", &datos, con_medida);
            let mut v = Vec::new();
            let r = traer(&format!(" {s}/a/Mi%20foto.jpg?w=3#x "), &salida, TOPE, &mut |x| v.push(x)).unwrap();
            assert_eq!(fs::read(&r).unwrap(), datos);
            assert!(v.is_sorted() && v.iter().all(|x| (0.0..=1.0).contains(x)) && v.is_empty() != con_medida, "{v:?}");
        }
        let mut hay: Vec<_> =
            fs::read_dir(&salida).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        hay.sort();
        assert_eq!(hay, ["Mi foto (2).png", "Mi foto.png"], "no pisa lo que había");
    }

    #[test]
    fn lo_que_no_vale_se_explica_y_no_deja_restos() {
        let d = TempDir::new().unwrap();
        let salida = d.path().join("Calco");
        let casos = [
            (servidor("200 OK", b"<!doctype html><html>", true), "no lleva"),
            (servidor("404 Not Found", b"", true), "ya no está"),
            (servidor("403 Forbidden", b"", true), "no deja"),
            (servidor("200 OK", &png(5000), true), "demasiado grande"),
            (servidor("200 OK", &png(5000), false), "demasiado grande"),
            ("http://127.0.0.1:9".into(), "conexión"),
        ];
        for (s, motivo) in casos {
            let e = format!("{:#}", traer(&format!("{s}/a.png"), &salida, 1000, &mut |_| {}).unwrap_err());
            assert!(e.contains(motivo), "{e}");
        }
        assert!(!salida.exists() || fs::read_dir(&salida).unwrap().count() == 0);
    }

    #[test]
    fn el_nombre_siempre_vale_en_windows() {
        for (u, n) in [
            ("https://a.com/Episodio%201.mp3?x=1", "Episodio 1"),
            ("https://a.com/ma%C3%B1ana.ogg", "mañana"),
            ("https://a.com/..%2F..%5Cx%3A%2A.png", "x"),
            ("https://a.com/CON.png", "CON_"),
            ("https://a.com/%ZZ%.png", "%ZZ%"),
            ("https://a.com/?format=jpg", "De la web"),
            ("https://a.com/media/Gx1?format=jpg", "Gx1"),
        ] {
            assert_eq!(nombre(u), n, "{u}");
        }
        assert!(nombre(&format!("https://a.com/{}.png", "ñ".repeat(500))).chars().count() <= 80);
    }
}
