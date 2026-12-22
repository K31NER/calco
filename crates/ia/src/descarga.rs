//! Trae los modelos: los copia si ya están en el equipo o los baja, y comprueba su huella.

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use calco_nucleo::ia::{Archivo, Paquete};
use sha2::{Digest, Sha256};

pub fn bajar(paquetes: &[Paquete], modelos: &Path, usuario: Option<&Path>, avance: &mut dyn FnMut(f32)) -> Result<()> {
    let faltan: Vec<_> = paquetes.iter().flat_map(|p| p.faltan(modelos).into_iter().map(|a| (*p, a))).collect();
    let total: u64 = faltan.iter().map(|(_, a)| a.descarga()).sum();
    let mut hecho = 0;
    let mut dicho = -1.0;
    for (p, a) in faltan {
        let carpeta = p.carpeta(modelos);
        fs::create_dir_all(&carpeta).with_context(|| format!("no se pudo crear {}", carpeta.display()))?;
        let mut sumar = |n: u64| {
            hecho += n;
            let x = (hecho as f64 / total.max(1) as f64).min(1.0) as f32;
            if x - dicho >= 0.005 {
                dicho = x;
                avance(x);
            }
        };
        traer(a, &carpeta, usuario, &mut sumar).with_context(|| format!("no se pudo descargar {}", p.nombre()))?;
    }
    Ok(())
}

fn traer(a: &Archivo, carpeta: &Path, usuario: Option<&Path>, sumar: &mut dyn FnMut(u64)) -> Result<()> {
    let destino = carpeta.join(a.nombre);
    let parte = carpeta.join(format!("{}.parte", a.nombre));
    let borrar = Limpiar(parte.clone());
    if let Some(aqui) = usuario.and_then(|u| ya_esta(a, u)) {
        // Copiarlo también comprueba que no cambió mientras tanto.
        if copiar(File::open(&aqui)?, &parte, a.bytes, a.sha256, &mut |_| {}).is_ok() {
            sumar(a.descarga());
            fs::rename(&parte, &destino)?;
            return Ok(());
        }
    }
    let agente: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(3600)))
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
        .build()
        .into();
    let cuerpo = agente.get(a.url).header("User-Agent", "Calco").call().context("¿hay conexión a internet?")?;
    let cuerpo = cuerpo.into_body().into_reader();
    if let Some((dentro, bytes, huella)) = a.en_zip {
        let zip = carpeta.join(format!("{}.zip.parte", a.nombre));
        let _borrar = Limpiar(zip.clone());
        copiar(cuerpo, &zip, bytes, huella, sumar)?;
        let mut z = zip::ZipArchive::new(File::open(&zip)?)?;
        copiar(z.by_name(dentro)?, &parte, a.bytes, a.sha256, &mut |_| {})?;
    } else {
        copiar(cuerpo, &parte, a.bytes, a.sha256, sumar)?;
    }
    fs::rename(&parte, &destino)?;
    drop(borrar);
    Ok(())
}

/// Borra lo que quedó a medias.
struct Limpiar(PathBuf);

impl Drop for Limpiar {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn copiar(mut de: impl Read, a: &Path, bytes: u64, huella: &str, sumar: &mut dyn FnMut(u64)) -> Result<()> {
    let mut f = File::create(a).with_context(|| format!("no se pudo crear {}", a.display()))?;
    let (mut h, mut n, mut buf) = (Sha256::new(), 0u64, vec![0; 1 << 17]);
    loop {
        let leido = de.read(&mut buf).context("se cortó la descarga")?;
        if leido == 0 {
            break;
        }
        n += leido as u64;
        ensure!(n <= bytes, "el archivo no es el esperado");
        f.write_all(&buf[..leido]).context("no se pudo guardar; ¿hay espacio en el disco?")?;
        h.update(&buf[..leido]);
        sumar(leido as u64);
    }
    if n != bytes {
        bail!("la descarga quedó incompleta");
    }
    ensure!(format!("{:x}", h.finalize()) == huella, "el archivo no es el esperado");
    f.sync_all()?;
    Ok(())
}

/// Dónde está ya este archivo, si está.
fn ya_esta(a: &Archivo, usuario: &Path) -> Option<PathBuf> {
    let vale = |r: PathBuf| r.metadata().is_ok_and(|m| m.is_file() && m.len() == a.bytes).then_some(r);
    a.local.iter().find_map(|l| match l.split_once("/*/") {
        None => vale(usuario.join(l)),
        Some((antes, luego)) => {
            fs::read_dir(usuario.join(antes)).ok()?.flatten().find_map(|c| vale(c.path().join(luego)))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn de_prueba() -> Archivo {
        Archivo {
            nombre: "a.bin",
            url: "https://127.0.0.1:9/nada",
            bytes: 4,
            // "hola"
            sha256: "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79",
            en_zip: None,
            local: &["x/b.bin", "hub/*/onnx/a.bin"],
            vnni: None,
        }
    }

    #[test]
    fn reutiliza_lo_que_ya_esta_en_el_equipo() {
        let (casa, d) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        fs::create_dir_all(casa.path().join("hub/r1")).unwrap();
        fs::create_dir_all(casa.path().join("hub/r2/onnx")).unwrap();
        fs::write(casa.path().join("hub/r2/onnx/a.bin"), "hola").unwrap();
        let mut n = 0;
        traer(&de_prueba(), d.path(), Some(casa.path()), &mut |x| n += x).unwrap();
        assert_eq!((fs::read(d.path().join("a.bin")).unwrap(), n), (b"hola".to_vec(), 4));
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1, "no deja restos");
    }

    #[test]
    fn no_acepta_un_archivo_cambiado() {
        let (casa, d) = (TempDir::new().unwrap(), TempDir::new().unwrap());
        fs::create_dir_all(casa.path().join("x")).unwrap();
        fs::write(casa.path().join("x/b.bin"), "otra").unwrap();
        assert!(traer(&de_prueba(), d.path(), Some(casa.path()), &mut |_| {}).is_err());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0, "no deja restos");
    }

    #[test]
    fn una_descarga_cortada_o_de_mas_se_rechaza() {
        let d = TempDir::new().unwrap();
        let a = de_prueba();
        for malo in [&b"hol"[..], b"hola!", b"halo"] {
            assert!(copiar(malo, &d.path().join("p"), a.bytes, a.sha256, &mut |_| {}).is_err());
        }
        copiar(&b"hola"[..], &d.path().join("p"), a.bytes, a.sha256, &mut |_| {}).unwrap();
    }
}
