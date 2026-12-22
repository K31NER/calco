//! Convierte archivos con la línea de comandos de Filee.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    thread,
};

use anyhow::{Context, Result, bail};
use calco_nucleo::Tipo;
use serde_json::Value;

use crate::sistema::{Jaula, programa};

/// Dónde está Filee, si está instalado.
pub fn buscar() -> Option<PathBuf> {
    let de = |v: &str, c: &str| std::env::var_os(v).map(|p| Path::new(&p).join(c));
    let carpetas = [de("ProgramFiles", "Filee"), de("LOCALAPPDATA", r"Programs\Filee"), de("LOCALAPPDATA", "Filee")];
    let path = std::env::var_os("PATH").unwrap_or_default();
    let todas = carpetas.into_iter().flatten().chain(std::env::split_paths(&path));
    todas.map(|c| c.join("filee-cli.exe")).find(|r| r.is_file())
}

/// Se pide como un formato más, pero lo que hace es quitar el fondo de una imagen.
pub const SIN_FONDO: &str = "sin fondo";

/// Los formatos que se ofrecen primero.
pub fn principales(t: Tipo) -> &'static [&'static str] {
    match t {
        Tipo::Imagen => &["webp", "jpg", "pdf", "svg"],
        Tipo::Audio => &["mp3", "wav", "ogg"],
        Tipo::Html => &["md", "pdf", "docx", "txt"],
        _ => &[],
    }
}

/// Las extensiones que Filee sabe leer. Tarda medio segundo.
pub fn extensiones(filee: &Path) -> Result<HashSet<String>> {
    let v = preguntar(filee, &["formats", "--json"])?;
    let formatos = v["formats"].as_array().context("Filee respondió algo que no se entiende")?;
    Ok(formatos.iter().flat_map(|f| textos(&f["extensions"])).collect())
}

/// A qué se puede convertir un archivo con esa extensión.
pub fn destinos(filee: &Path, extension: &str) -> Result<Vec<String>> {
    let v = preguntar(filee, &["formats", &extension.to_lowercase(), "--json"])?;
    Ok(textos(&v["targets"]).collect())
}

fn textos(v: &Value) -> impl Iterator<Item = String> {
    v.as_array().into_iter().flatten().filter_map(|t| t.as_str().map(str::to_lowercase))
}

fn preguntar(filee: &Path, args: &[&str]) -> Result<Value> {
    let s = programa(filee).args(args).stdin(Stdio::null()).output().context("no se pudo abrir Filee")?;
    leer(&s.stdout)
}

fn leer(json: &[u8]) -> Result<Value> {
    let v: Value = serde_json::from_slice(json).context("Filee respondió algo que no se entiende")?;
    if let Some(e) = v["error"].as_str() {
        bail!("Filee: {e}");
    }
    Ok(v)
}

/// Lo que se va a convertir.
#[derive(Debug, Clone, PartialEq)]
pub enum Entrada {
    Archivo(PathBuf),
    /// Algo que no es un archivo todavía, con el nombre que tendrá.
    Datos(String, Vec<u8>),
}

/// Una conversión en marcha. Al soltarla se cancela.
pub struct Conversion {
    proceso: Arc<Mutex<Proceso>>,
}

enum Proceso {
    SinAbrir,
    Abierto { _jaula: Jaula },
    Cancelado,
}

impl Conversion {
    /// Llama a `avisar`, desde otro hilo, con los archivos creados en `salida`.
    pub fn empezar(
        filee: PathBuf,
        entrada: Entrada,
        a: String,
        salida: PathBuf,
        avisar: impl FnOnce(Result<Vec<PathBuf>>) + Send + 'static,
    ) -> Result<Conversion> {
        let proceso = Arc::new(Mutex::new(Proceso::SinAbrir));
        let p = proceso.clone();
        thread::Builder::new().name("conversor".into()).spawn(move || {
            avisar(convertir(&filee, &entrada, &a, &salida, &p));
        })?;
        Ok(Conversion { proceso })
    }
}

impl Drop for Conversion {
    fn drop(&mut self) {
        *self.proceso.lock().unwrap_or_else(PoisonError::into_inner) = Proceso::Cancelado;
    }
}

fn convertir(
    filee: &Path,
    entrada: &Entrada,
    a: &str,
    salida: &Path,
    proceso: &Mutex<Proceso>,
) -> Result<Vec<PathBuf>> {
    let mut provisional = None;
    let origen = match entrada {
        Entrada::Archivo(r) => r.clone(),
        Entrada::Datos(nombre, datos) => {
            let c = Provisional::nueva()?;
            let r = c.0.join(nombre);
            fs::write(&r, datos).context("no se pudo preparar el archivo")?;
            provisional = Some(c);
            r
        }
    };
    fs::create_dir_all(salida).with_context(|| format!("no se pudo crear {}", salida.display()))?;
    let hijo = {
        let mut p = proceso.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*p, Proceso::Cancelado) {
            bail!("cancelado");
        }
        let hijo = programa(filee)
            .arg("convert")
            .arg(&origen)
            .args(if a == SIN_FONDO { ["--preset", "remove-background"] } else { ["--to", a] })
            .args(["--json", "-o"])
            .arg(salida)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("no se pudo abrir Filee")?;
        *p = Proceso::Abierto { _jaula: Jaula::de(&hijo)? };
        hijo
    };
    let v = leer(&hijo.wait_with_output()?.stdout)?;
    drop(provisional);
    let archivos = v["files"].as_array().context("Filee respondió algo que no se entiende")?;
    let salidas = |f: &Value| -> Vec<PathBuf> {
        f["outputs"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(PathBuf::from)).collect()
    };
    let hechos: Vec<PathBuf> = archivos.iter().flat_map(salidas).filter(|r| r.exists()).collect();
    if hechos.is_empty() {
        let motivo = archivos.iter().find_map(|f| f["error"].as_str()).unwrap_or("no creó ningún archivo");
        bail!("Filee no pudo convertirlo: {}", motivo.chars().take(160).collect::<String>());
    }
    Ok(hechos)
}

/// Una carpeta temporal que se borra sola.
struct Provisional(PathBuf);

impl Provisional {
    fn nueva() -> Result<Provisional> {
        let base = std::env::temp_dir();
        for n in 0..1000 {
            let c = base.join(format!("calco-{}-{n}", std::process::id()));
            match fs::create_dir(&c) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                r => return r.map(|()| Provisional(c)).context("no se pudo preparar el archivo"),
            }
        }
        bail!("no se pudo preparar el archivo")
    }
}

impl Drop for Provisional {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// El HTML copiado es un trozo: así Filee lee bien sus tildes.
pub fn pagina(html: &str) -> Vec<u8> {
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>Copiado</title></head><body>{html}</body></html>"
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    use tempfile::TempDir;

    use super::*;

    /// Un Filee de mentira: tarda, falla o copia la entrada, según el formato pedido.
    fn falso(d: &Path) -> PathBuf {
        let r = d.join("filee.cmd");
        let guion = "@echo off\r\nif \"%4\"==\"tarda\" ping -n 60 127.0.0.1 >nul\r\n\
            if \"%4\"==\"falla\" (echo {\"files\":[{\"outputs\":[],\"error\":\"imagen rota\"}]}& exit /b 1)\r\n\
            if \"%4\"==\"raro\" (echo {\"error\":\"formato desconocido\"}& exit /b 2)\r\n\
            copy %2 \"%~7\\hecho.%4\" >nul\r\n\
            set \"s=%~7\\hecho.%4\"\r\nset \"s=%s:\\=/%\"\r\n\
            echo {\"files\":[{\"outputs\":[\"%s%\"]}]}\r\n";
        fs::write(&r, guion).unwrap();
        r
    }

    fn pedir(filee: PathBuf, e: Entrada, a: &str, s: &Path) -> (Conversion, mpsc::Receiver<Result<Vec<PathBuf>>>) {
        let (avisa, espera) = mpsc::channel();
        let c = Conversion::empezar(filee, e, a.into(), s.into(), move |r| drop(avisa.send(r))).unwrap();
        (c, espera)
    }

    #[test]
    fn convierte_explica_los_fallos_y_se_cancela() {
        let d = TempDir::new().unwrap();
        let (filee, salida) = (falso(d.path()), d.path().join("no existe"));
        let datos = || Entrada::Datos("Captura.png".into(), b"hola".to_vec());
        let espera = Duration::from_secs(20);

        let (_c, r) = pedir(filee.clone(), datos(), "webp", &salida);
        let hechos = r.recv_timeout(espera).unwrap().unwrap();
        assert_eq!(fs::read(&hechos[0]).unwrap(), b"hola");
        assert_eq!(hechos.len(), 1);

        let (_c, r) = pedir(filee.clone(), datos(), SIN_FONDO, &salida);
        assert!(r.recv_timeout(espera).unwrap().unwrap()[0].ends_with("hecho.remove-background"));

        for (a, motivo) in [("falla", "imagen rota"), ("raro", "formato desconocido")] {
            let (_c, r) = pedir(filee.clone(), datos(), a, &salida);
            let e = format!("{:#}", r.recv_timeout(espera).unwrap().unwrap_err());
            assert!(e.contains(motivo), "{e}");
        }

        let (c, r) = pedir(filee, datos(), "tarda", &salida);
        thread::sleep(Duration::from_millis(500));
        let t = Instant::now();
        drop(c);
        assert!(r.recv_timeout(espera).unwrap().is_err());
        assert!(t.elapsed() < Duration::from_secs(5), "se cierra también lo que abrió Filee");
    }

    /// Con el Filee instalado: `cargo test -p calco conversor -- --ignored`
    #[test]
    #[ignore = "necesita Filee"]
    fn con_filee_de_verdad() {
        let filee = buscar().expect("Filee no está instalado");
        let ext = extensiones(&filee).unwrap();
        assert!(["png", "docx", "m4a", "html"].iter().all(|e| ext.contains(*e)));
        assert!(destinos(&filee, "PNG").unwrap().contains(&"webp".to_owned()));
        let d = TempDir::new().unwrap();
        let html = Entrada::Datos("Copiado.html".into(), pagina("<h1>Título</h1><p>Mañana <b>sí</b></p>"));
        let (_c, r) = pedir(filee.clone(), html, "md", &d.path().join("Año ñ"));
        let hechos = r.recv_timeout(Duration::from_secs(60)).unwrap().unwrap();
        let md = fs::read_to_string(&hechos[0]).unwrap();
        assert!(md.contains("# Título") && md.contains("**sí**"), "{md}");

        // Un cuadro rojo sobre blanco.
        let foto = d.path().join("cuadro.png");
        let color = |x, y| if (30..70).contains(&x) && (30..70).contains(&y) { [200, 0, 0] } else { [255; 3] };
        image::RgbImage::from_fn(100, 100, |x, y| image::Rgb(color(x, y))).save(&foto).unwrap();
        let (_c, r) = pedir(filee, Entrada::Archivo(foto), SIN_FONDO, d.path());
        let hechos = r.recv_timeout(Duration::from_secs(60)).unwrap().unwrap();
        let i = image::open(&hechos[0]).unwrap().into_rgba8();
        assert_eq!((i.get_pixel(5, 5).0[3], i.get_pixel(50, 50).0[3]), (0, 255));
    }
}
