//! Lo que se elige en Ajustes, guardado en `ajustes.json`.

use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::Path,
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{Apertura, historial::apartar};

const ARCHIVO: &str = "ajustes.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Diseno {
    Lista,
    #[default]
    Foco,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tema {
    #[default]
    Windows,
    Oscuro,
    Claro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tamano {
    S,
    #[default]
    M,
    L,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Atajo {
    WinV,
    CtrlAltV,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Limpieza {
    AlApagar,
    #[default]
    CadaDia,
    /// De 2 a 7 días.
    CadaDias(u8),
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    pub diseno: Diseno,
    pub tema: Tema,
    pub tamano: Tamano,
    /// `None` la primera vez: hay que preguntar.
    pub atajo: Option<Atajo>,
    pub limpieza: Limpieza,
    /// Inicio de sesión de Windows en el que se limpió por última vez; 0 si no se sabe.
    pub sesion: i64,
}

impl Ajustes {
    /// Lo guardado o, la primera vez, los valores iniciales. Si está dañado se aparta. Si
    /// no se deja leer, falla: seguir con otros valores borraría historial de más.
    pub fn leer(carpeta: &Path) -> Result<(Ajustes, Apertura)> {
        let ruta = carpeta.join(ARCHIVO);
        let Some(contenido) = leer_con_paciencia(&ruta).context("no se pudieron leer los ajustes")? else {
            return Ok((Ajustes::default(), Apertura::Normal));
        };
        let Ok(mut a) = serde_json::from_slice::<Ajustes>(&contenido) else {
            let apartada = apartar(&ruta)?;
            // No se sabe qué se había elegido: la opción que menos borra.
            let a = Ajustes { limpieza: Limpieza::CadaDias(7), ..Default::default() };
            return Ok((a, Apertura::Recuperada { apartada }));
        };
        if let Limpieza::CadaDias(d) = &mut a.limpieza {
            *d = (*d).clamp(2, 7);
        }
        Ok((a, Apertura::Normal))
    }

    /// Escribe en un temporal y luego lo cambia por el bueno: nunca queda a medias.
    pub fn guardar(&self, carpeta: &Path) -> Result<()> {
        let temporal = carpeta.join("ajustes.json.nuevo");
        let escribir = |json: Vec<u8>| {
            let mut f = fs::File::create(&temporal)?;
            f.write_all(&json)?;
            // Sin esto, un corte de luz puede dejar el nombre bueno con el archivo vacío.
            f.sync_all()
        };
        escribir(serde_json::to_vec_pretty(self)?).context("no se pudieron guardar los ajustes")?;
        fs::rename(&temporal, carpeta.join(ARCHIVO)).context("no se pudieron guardar los ajustes")
    }
}

/// `None` si no existe. Un antivirus o una copia de seguridad pueden tenerlo abierto un
/// momento: se insiste durante un segundo.
fn leer_con_paciencia(ruta: &Path) -> io::Result<Option<Vec<u8>>> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn con(json: &str) -> Ajustes {
        let d = TempDir::new().unwrap();
        fs::write(d.path().join(ARCHIVO), json).unwrap();
        Ajustes::leer(d.path()).unwrap().0
    }

    #[test]
    fn valores_iniciales() {
        let d = TempDir::new().unwrap();
        let (a, _) = Ajustes::leer(d.path()).unwrap();
        assert_eq!((a.diseno, a.tema, a.tamano), (Diseno::Foco, Tema::Windows, Tamano::M));
        assert_eq!((a.atajo, a.limpieza, a.sesion), (None, Limpieza::CadaDia, 0));
    }

    #[test]
    fn se_guardan_y_se_leen() {
        let d = TempDir::new().unwrap();
        let a = Ajustes {
            diseno: Diseno::Lista,
            tema: Tema::Claro,
            tamano: Tamano::L,
            atajo: Some(Atajo::WinV),
            limpieza: Limpieza::CadaDias(5),
            sesion: 7,
        };
        a.guardar(d.path()).unwrap();
        a.guardar(d.path()).unwrap();
        assert_eq!(Ajustes::leer(d.path()).unwrap(), (a, Apertura::Normal));
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1, "no deja temporales");
    }

    #[test]
    fn ajustes_danados_se_apartan_y_no_borran_de_mas() {
        for roto in ["{no es json", ""] {
            let d = TempDir::new().unwrap();
            fs::write(d.path().join(ARCHIVO), roto).unwrap();
            let (a, apertura) = Ajustes::leer(d.path()).unwrap();
            // Sin saber qué se había elegido, lo prudente es lo que menos borra.
            assert_eq!(a, Ajustes { limpieza: Limpieza::CadaDias(7), ..Default::default() });
            let Apertura::Recuperada { apartada } = apertura else { panic!("{apertura:?}") };
            assert_eq!(fs::read_to_string(apartada).unwrap(), roto);
            assert!(!d.path().join(ARCHIVO).exists());
        }
    }

    /// Un antivirus o una copia de seguridad pueden tenerlo abierto un momento.
    #[test]
    fn ajustes_ocupados_se_esperan_o_fallan_sin_tocarlos() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = TempDir::new().unwrap();
        let a = Ajustes { limpieza: Limpieza::CadaDias(5), ..Default::default() };
        a.guardar(d.path()).unwrap();
        let cerrar = || fs::OpenOptions::new().read(true).share_mode(0).open(d.path().join(ARCHIVO)).unwrap();

        let ocupado = cerrar();
        assert!(Ajustes::leer(d.path()).is_err());
        let soltar = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(ocupado);
        });
        assert_eq!(Ajustes::leer(d.path()).unwrap(), (a, Apertura::Normal));
        soltar.join().unwrap();
    }

    #[test]
    fn un_campo_que_falta_usa_su_valor_inicial() {
        let a = con(r#"{"diseno":"Lista"}"#);
        assert_eq!((a.diseno, a.tamano), (Diseno::Lista, Tamano::M));
    }

    #[test]
    fn los_dias_se_limitan() {
        assert_eq!(con(r#"{"limpieza":{"CadaDias":1}}"#).limpieza, Limpieza::CadaDias(2));
        assert_eq!(con(r#"{"limpieza":{"CadaDias":30}}"#).limpieza, Limpieza::CadaDias(7));
        assert_eq!(con(r#"{"limpieza":{"CadaDias":4}}"#).limpieza, Limpieza::CadaDias(4));
    }
}
