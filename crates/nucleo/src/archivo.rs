//! Leer y escribir archivos pequeños sin dejarlos nunca a medias.

use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::Path,
    thread,
    time::Duration,
};

/// `None` si no existe. Un antivirus o una copia de seguridad pueden tenerlo abierto un
/// momento: se insiste durante un segundo.
pub fn leer(ruta: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut intentos = 0;
    loop {
        match fs::read(ruta) {
            Ok(b) => return Ok(Some(b)),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) if intentos == 20 => return Err(e),
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
        intentos += 1;
    }
}

/// Escribe en un temporal y luego lo cambia por el bueno.
pub fn escribir(ruta: &Path, contenido: &[u8]) -> io::Result<()> {
    let mut temporal = ruta.as_os_str().to_owned();
    temporal.push(".nuevo");
    let mut f = fs::File::create(&temporal)?;
    f.write_all(contenido)?;
    // Sin esto, un corte de luz puede dejar el nombre bueno con el archivo vacío.
    f.sync_all()?;
    drop(f);
    fs::rename(&temporal, ruta)
}
