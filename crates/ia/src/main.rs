#![windows_subsystem = "windows"]

use std::{
    io::{self, BufReader},
    path::PathBuf,
    sync::mpsc,
    thread,
};

use calco_ia::Taller;
use calco_nucleo::ia::{Peticion, Respuesta, enviar, recibir};

/// Atiende peticiones por la entrada estándar hasta que Calco la cierra.
fn main() -> io::Result<()> {
    let modelos = std::env::args_os().nth(1).map(PathBuf::from);
    let Some(modelos) = modelos else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "falta la carpeta de los modelos"));
    };
    let mut taller = Taller::nuevo(modelos, std::env::home_dir());
    // La entrada se lee aparte: durante una captura siguen llegando órdenes.
    let (manda, ordenes) = mpsc::channel();
    thread::spawn(move || {
        let mut de = BufReader::new(io::stdin().lock());
        while let Ok(Some(p)) = recibir::<Peticion>(&mut de) {
            if manda.send(p).is_err() {
                break;
            }
        }
    });
    let mut a = io::stdout().lock();
    while let Ok((p, adjunto)) = ordenes.recv() {
        // Si Calco ya no escucha, el siguiente envío o la lectura lo dirán.
        let mut decir = |r| drop(enviar(&mut a, &r, &[]));
        let r = match p {
            Peticion::Capturar(c) => taller.capturar(c, &ordenes, &mut decir),
            // Llegaron cuando la captura ya había terminado.
            Peticion::Pausar | Peticion::Reanudar | Peticion::Parar => continue,
            p => taller.atender(p, &adjunto, &mut |x| decir(Respuesta::Avance(x))),
        };
        enviar(&mut a, &r, &[])?;
    }
    Ok(())
}
