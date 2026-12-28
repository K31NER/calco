//! Lo que se elige en Ajustes, guardado en `ajustes.json`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{
    Apertura, Color, archivo,
    captura::AjustesCaptura,
    historial::apartar,
    ia::{Transcriptor, Voz},
};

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

/// Cuánto tiempo sin usarse se queda cargada la IA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Reposo {
    AlTerminar,
    Dos,
    #[default]
    Cinco,
    Quince,
}

impl Reposo {
    pub fn minutos(self) -> u8 {
        match self {
            Reposo::AlTerminar => 0,
            Reposo::Dos => 2,
            Reposo::Cinco => 5,
            Reposo::Quince => 15,
        }
    }
}

/// Dónde queda lo que se convierte.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Salida {
    /// En la carpeta Calco de Descargas, y en la lista de lo copiado.
    #[default]
    Calco,
    Escritorio,
    Carpeta(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    pub diseno: Diseno,
    pub tema: Tema,
    pub tamano: Tamano,
    /// `None` la primera vez: hay que preguntar.
    pub atajo: Option<Atajo>,
    pub limpieza: Limpieza,
    pub transcriptor: Transcriptor,
    pub voz: Voz,
    pub reposo: Reposo,
    pub salida: Salida,
    /// Abrir Calco al iniciar Windows. `None` si no se ha tocado: sí.
    pub arranque: Option<bool>,
    /// Lo de pasar a texto lo que suena.
    pub captura: AjustesCaptura,
    /// Inicio de sesión de Windows en el que se limpió por última vez; 0 si no se sabe.
    pub sesion: i64,
    /// En qué idioma se transcribe. `None` es que lo adivine el modelo, si sabe.
    pub idioma: Option<String>,
    /// El último idioma al que se eligió traducir.
    pub traducir_a: Option<String>,
    pub color: Color,
    /// Con qué reglas se guardó. En un archivo de antes de TinyASR no está: 0.
    #[serde(default)]
    pub version: u32,
}

const VERSION: u32 = 2;

impl Default for Ajustes {
    fn default() -> Ajustes {
        let transcriptor = Transcriptor::default();
        Ajustes {
            diseno: Default::default(),
            tema: Default::default(),
            tamano: Default::default(),
            atajo: None,
            limpieza: Default::default(),
            transcriptor,
            voz: Default::default(),
            reposo: Default::default(),
            salida: Default::default(),
            arranque: None,
            captura: Default::default(),
            sesion: 0,
            idioma: transcriptor.idioma_inicial(),
            traducir_a: None,
            color: Default::default(),
            version: VERSION,
        }
    }
}

impl Ajustes {
    /// Lo guardado o, la primera vez, los valores iniciales. Si está dañado se aparta. Si
    /// no se deja leer, falla: seguir con otros valores borraría historial de más.
    pub fn leer(carpeta: &Path) -> Result<(Ajustes, Apertura)> {
        let ruta = carpeta.join(ARCHIVO);
        let Some(contenido) = archivo::leer(&ruta).context("no se pudieron leer los ajustes")? else {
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
        if a.version < VERSION {
            // Whistle venía puesto: no se sabe si alguien lo eligió. Cohere sí se eligió.
            if a.transcriptor == Transcriptor::Whistle {
                a.transcriptor = Transcriptor::Tiny;
            }
            a.idioma = a.transcriptor.idioma_inicial();
            a.version = VERSION;
        }
        a.poner_transcriptor(a.transcriptor);
        a.captura.limitar();
        Ok((a, Apertura::Normal))
    }

    /// Cambia el modelo. El idioma se conserva si el nuevo lo tiene.
    pub fn poner_transcriptor(&mut self, t: Transcriptor) {
        self.transcriptor = t;
        let vale = match &self.idioma {
            Some(i) => t.idiomas().iter().any(|x| x.codigo == i),
            None => t.automatico(),
        };
        if !vale {
            self.idioma = t.idioma_inicial();
        }
    }

    pub fn guardar(&self, carpeta: &Path) -> Result<()> {
        archivo::escribir(&carpeta.join(ARCHIVO), &serde_json::to_vec_pretty(self)?)
            .context("no se pudieron guardar los ajustes")
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::captura::{Escucha, Lado, Modo};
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
        assert_eq!((a.transcriptor, a.voz, a.reposo), (Transcriptor::Tiny, Voz::Windows, Reposo::Cinco));
        assert_eq!((a.idioma.as_deref(), a.traducir_a, a.color), (Some("es"), None, Color::Calco));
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
            transcriptor: Transcriptor::Cohere,
            voz: Voz::Supertonic,
            reposo: Reposo::Quince,
            salida: Salida::Carpeta("C:/Año ñ".into()),
            arranque: Some(false),
            captura: AjustesCaptura {
                modo: Modo::Reunion,
                escucha_portapapeles: Escucha::Ambos,
                escucha_reunion: Escucha::Microfono,
                tope: 1,
                cada: 60,
                carpeta: Some("C:/Actas ñ".into()),
                marcador: true,
                lado: Lado::Derecha,
                sitio: Some(0.25),
            },
            sesion: 7,
            idioma: Some("fr".into()),
            version: 2,
            traducir_a: Some("de".into()),
            color: Color::Otro(0x7c3aed),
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
    fn los_ajustes_viejos_pasan_a_tinyasr() {
        let voz = |json: &str| {
            let a = con(json);
            (a.transcriptor, a.idioma, a.version)
        };
        let es = Some("es".to_string());
        assert_eq!(voz(r#"{"transcriptor":"Whistle"}"#), (Transcriptor::Tiny, es.clone(), 2));
        assert_eq!(voz(r#"{"diseno":"Lista"}"#), (Transcriptor::Tiny, es.clone(), 2));
        assert_eq!(voz(r#"{"transcriptor":"Cohere"}"#), (Transcriptor::Cohere, None, 2));
        // Quien vuelve a Whistle se queda en Whistle.
        let elegido = r#"{"transcriptor":"Whistle","idioma":null,"version":2}"#;
        assert_eq!(voz(elegido), (Transcriptor::Whistle, None, 2));
        // Un idioma que el modelo no tiene, por ejemplo cambiado a mano.
        assert_eq!(voz(r#"{"transcriptor":"Tiny","idioma":"xx","version":2}"#), (Transcriptor::Tiny, es, 2));
    }

    #[test]
    fn el_idioma_se_conserva_si_se_puede() {
        use Transcriptor::*;
        let pasar = |de, idioma: Option<&str>, a| {
            let mut x = Ajustes { transcriptor: de, idioma: idioma.map(Into::into), ..Default::default() };
            x.poner_transcriptor(a);
            assert_eq!(x.transcriptor, a);
            x.idioma
        };
        assert_eq!(pasar(Tiny, Some("es"), Whistle).as_deref(), Some("es"));
        assert_eq!(pasar(Tiny, Some("ja"), Whistle), None);
        assert_eq!(pasar(Tiny, Some("ja"), Cohere), None);
        assert_eq!(pasar(Whistle, None, Tiny).as_deref(), Some("es"));
        assert_eq!(pasar(Whistle, Some("fr"), Tiny).as_deref(), Some("fr"));
    }

    #[test]
    fn al_terminar_suelta_enseguida() {
        assert_eq!(Reposo::AlTerminar.minutos(), 0);
    }

    #[test]
    fn un_campo_que_falta_usa_su_valor_inicial() {
        let a = con(r#"{"diseno":"Lista"}"#);
        assert_eq!((a.diseno, a.tamano), (Diseno::Lista, Tamano::M));
        assert_eq!(a.captura, AjustesCaptura::default());
        let c = con(r#"{"captura":{"modo":"Reunion","tope":99,"cada":0,"sitio":7}}"#).captura;
        assert_eq!((c.modo, c.escucha(), c.tope, c.cada), (Modo::Reunion, Escucha::Ambos, 5, 30));
        assert_eq!((c.sitio, c.carpeta), (Some(1.0), None));
    }

    #[test]
    fn los_dias_se_limitan() {
        assert_eq!(con(r#"{"limpieza":{"CadaDias":1}}"#).limpieza, Limpieza::CadaDias(2));
        assert_eq!(con(r#"{"limpieza":{"CadaDias":30}}"#).limpieza, Limpieza::CadaDias(7));
        assert_eq!(con(r#"{"limpieza":{"CadaDias":4}}"#).limpieza, Limpieza::CadaDias(4));
    }
}
