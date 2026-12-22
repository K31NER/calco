//! Lo que se elige en Ajustes, guardado en `ajustes.json`.

use std::{fs, path::Path};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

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
    /// Lo guardado; si falta o está dañado, los valores iniciales.
    pub fn leer(carpeta: &Path) -> Ajustes {
        let leido = fs::read(carpeta.join(ARCHIVO)).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let mut a: Ajustes = leido.unwrap_or_default();
        if let Limpieza::CadaDias(d) = &mut a.limpieza {
            *d = (*d).clamp(2, 7);
        }
        a
    }

    /// Escribe en un temporal y luego lo cambia por el bueno: nunca queda a medias.
    pub fn guardar(&self, carpeta: &Path) -> Result<()> {
        let temporal = carpeta.join("ajustes.json.nuevo");
        fs::write(&temporal, serde_json::to_vec_pretty(self)?).context("no se pudieron guardar los ajustes")?;
        fs::rename(&temporal, carpeta.join(ARCHIVO)).context("no se pudieron guardar los ajustes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn con(json: &str) -> Ajustes {
        let d = TempDir::new().unwrap();
        fs::write(d.path().join(ARCHIVO), json).unwrap();
        Ajustes::leer(d.path())
    }

    #[test]
    fn valores_iniciales() {
        let d = TempDir::new().unwrap();
        let a = Ajustes::leer(d.path());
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
        assert_eq!(Ajustes::leer(d.path()), a);
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1, "no deja temporales");
    }

    #[test]
    fn ajustes_danados_vuelven_al_inicio() {
        assert_eq!(con("{no es json"), Ajustes::default());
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
