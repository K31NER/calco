#![windows_subsystem = "windows"]

use std::{
    io::{self, BufReader},
    path::PathBuf,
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
    let mut de = BufReader::new(io::stdin().lock());
    let mut a = io::stdout().lock();
    while let Some((p, adjunto)) = recibir::<Peticion>(&mut de)? {
        // Si Calco ya no escucha, el siguiente envío o la lectura lo dirán.
        let r = taller.atender(p, &adjunto, &mut |x| drop(enviar(&mut a, &Respuesta::Avance(x), &[])));
        enviar(&mut a, &r, &[])?;
    }
    Ok(())
}
