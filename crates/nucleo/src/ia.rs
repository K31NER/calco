//! Lo que se dicen Calco y su proceso de IA, y los modelos que hacen falta.
//!
//! Cada mensaje es una línea de JSON. Una petición puede llevar detrás una imagen.

use std::{
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};

use crate::{
    captura::{Escucha, Frase},
    idiomas::{self, Idioma},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Transcriptor {
    #[default]
    Tiny,
    Whistle,
    Cohere,
}

impl Transcriptor {
    /// Los idiomas que se le pueden fijar.
    pub fn idiomas(self) -> &'static [Idioma] {
        match self {
            Transcriptor::Tiny => idiomas::TINY,
            // A Cohere se lo dice Whistle, así que son los mismos.
            Transcriptor::Whistle | Transcriptor::Cohere => idiomas::WHISTLE,
        }
    }

    /// Reconoce el idioma él solo.
    pub fn automatico(self) -> bool {
        self != Transcriptor::Tiny
    }

    pub fn idioma_inicial(self) -> Option<String> {
        (!self.automatico()).then(|| "es".into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Voz {
    #[default]
    Windows,
    Supertonic,
}

/// Pasar a texto lo que suena, hasta que se diga `Parar` o se llegue al tope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Captura {
    pub escucha: Escucha,
    pub con: Transcriptor,
    pub idioma: Option<String>,
    pub tope_s: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Peticion {
    /// La imagen va detrás, en PNG.
    SacarTexto,
    Transcribir {
        ruta: PathBuf,
        con: Transcriptor,
        /// `None` es que lo adivine, si el modelo sabe.
        idioma: Option<String>,
    },
    Traducir {
        texto: String,
        /// `None` es que lo detecte.
        de: Option<String>,
        /// El que se prefiere: si el texto ya está en él, o no hay, lo decide [`idiomas::destino`].
        a: Option<String>,
    },
    /// Termina cuando deja de sonar.
    Escuchar {
        texto: String,
        con: Voz,
    },
    /// Deja `<nombre>.png` en la carpeta, sin el fondo. La imagen va detrás. Responde con la ruta.
    QuitarFondo {
        carpeta: PathBuf,
        nombre: String,
    },
    Bajar {
        paquetes: Vec<Paquete>,
    },
    /// Baja una imagen o un audio de la web a esa carpeta. Responde con la ruta.
    Traer {
        url: String,
        carpeta: PathBuf,
    },
    /// Hace sonar un audio desde un punto, de 0 a 1. Avisa de por dónde va y termina al acabar.
    Reproducir {
        ruta: PathBuf,
        desde: f32,
    },
    Capturar(Captura),
    /// Estas tres van durante una captura y no tienen respuesta propia.
    Pausar,
    Reanudar,
    Parar,
}

impl Peticion {
    /// Los modelos que necesita.
    pub fn paquetes(&self) -> Vec<Paquete> {
        use Paquete::*;
        match self {
            Peticion::SacarTexto => vec![Motor, Ocria],
            Peticion::Transcribir { con: Transcriptor::Tiny, idioma, .. } => {
                [TinyComun].into_iter().chain(idioma.as_deref().and_then(idiomas::paquete_de)).collect()
            }
            Peticion::Transcribir { con: Transcriptor::Whistle, .. } => vec![Whistle],
            // Cohere necesita saber el idioma; si no se eligió, se lo dice Whistle.
            Peticion::Transcribir { con: Transcriptor::Cohere, idioma: None, .. } => vec![Motor, Whistle, Cohere],
            Peticion::Transcribir { con: Transcriptor::Cohere, .. } => vec![Motor, Cohere],
            Peticion::Traducir { .. } => vec![Motor, Versor],
            Peticion::Escuchar { con: Voz::Windows, .. } | Peticion::Reproducir { .. } | Peticion::Traer { .. } => {
                vec![]
            }
            Peticion::Escuchar { con: Voz::Supertonic, .. } => vec![Motor, Supertonic],
            Peticion::QuitarFondo { .. } => vec![Motor, Fondo],
            Peticion::Bajar { paquetes } => paquetes.clone(),
            Peticion::Capturar(c) => {
                Peticion::Transcribir { ruta: PathBuf::new(), con: c.con, idioma: c.idioma.clone() }.paquetes()
            }
            Peticion::Pausar | Peticion::Reanudar | Peticion::Parar => vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Respuesta {
    /// De 0 a 1.
    Avance(f32),
    /// El resultado. Es lo último.
    Texto(String),
    /// Una traducción, de qué idioma y a cuál. Es lo último.
    Traducido {
        texto: String,
        de: String,
        a: String,
    },
    /// Terminó y no hay nada que enseñar.
    Hecho,
    Fallo(String),
    /// Ya se está grabando, aunque el modelo siga cargando.
    Grabando,
    /// Algo que se acaba de entender.
    Oido(Frase),
    /// Algo va mal, pero la captura sigue.
    Aviso(String),
}

impl Respuesta {
    /// Después de esta no llega nada más de ese pedido.
    pub fn es_final(&self) -> bool {
        matches!(self, Respuesta::Texto(_) | Respuesta::Hecho | Respuesta::Fallo(_))
    }
}

/// Lo que cabe en una imagen de petición; evita reservar memoria por un número absurdo.
const MAX_ADJUNTO: u64 = 256 << 20;

#[derive(Serialize, Deserialize)]
struct Sobre<T> {
    mensaje: T,
    #[serde(default)]
    adjunto: u64,
}

pub fn enviar<T: Serialize>(a: &mut impl Write, mensaje: &T, adjunto: &[u8]) -> io::Result<()> {
    let mut linea = serde_json::to_vec(&Sobre { mensaje, adjunto: adjunto.len() as u64 })?;
    linea.push(b'\n');
    a.write_all(&linea)?;
    a.write_all(adjunto)?;
    a.flush()
}

/// El siguiente mensaje, o `None` si se cerró el otro lado.
pub fn recibir<T: DeserializeOwned>(de: &mut impl BufRead) -> io::Result<Option<(T, Vec<u8>)>> {
    let mut linea = Vec::new();
    if de.read_until(b'\n', &mut linea)? == 0 {
        return Ok(None);
    }
    let sobre: Sobre<T> = serde_json::from_slice(&linea)?;
    if sobre.adjunto > MAX_ADJUNTO {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "adjunto demasiado grande"));
    }
    let mut adjunto = vec![0; sobre.adjunto as usize];
    de.read_exact(&mut adjunto)?;
    Ok(Some((sobre.mensaje, adjunto)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Paquete {
    /// ONNX Runtime, que usan todos menos Whistle.
    Motor,
    Ocria,
    Whistle,
    Versor,
    Cohere,
    Supertonic,
    Fondo,
    /// Lo que TinyASR usa en todos los idiomas: oír dónde hay voz y separar en párrafos.
    TinyComun,
    /// Uno de los paquetes de idiomas de TinyASR, por su posición en la tabla.
    Tiny(u8),
}

/// Un archivo de un modelo. La revisión es fija y se comprueba la huella.
#[derive(Debug)]
pub struct Archivo {
    pub nombre: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    /// La de `nombre`; si se baja un `.gz`, la del `.gz`.
    pub sha256: &'static str,
    /// Si lo que se baja es un ZIP: su ruta dentro, y el tamaño y la huella del ZIP.
    pub en_zip: Option<(&'static str, u64, &'static str)>,
    /// Si lo que se baja es un `.gz`, su tamaño.
    pub en_gz: Option<u64>,
    /// Dónde puede estar ya en este equipo, desde la carpeta del usuario. `*` es cualquier carpeta.
    pub local: &'static [&'static str],
    /// Con qué procesadores hace falta: con VNNI, sin él o (`None`) siempre.
    pub vnni: Option<bool>,
}

impl Archivo {
    /// Lo que hay que descargar.
    pub fn descarga(&self) -> u64 {
        self.en_zip.map(|z| z.1).or(self.en_gz).unwrap_or(self.bytes)
    }

    /// Otra copia que ya tenga el usuario, por ejemplo la que bajó otro programa.
    pub fn en_este_equipo(&self, usuario: &Path) -> Option<PathBuf> {
        let vale = |r: PathBuf| r.metadata().is_ok_and(|m| m.is_file() && m.len() == self.bytes).then_some(r);
        self.local.iter().find_map(|l| match l.split_once("/*/") {
            None => vale(usuario.join(l)),
            Some((antes, luego)) => {
                std::fs::read_dir(usuario.join(antes)).ok()?.flatten().find_map(|c| vale(c.path().join(luego)))
            }
        })
    }

    fn sirve(&self) -> bool {
        self.vnni.is_none_or(|v| v == tiene_vnni())
    }
}

/// Las instrucciones que necesita la variante rápida de OCRia.
fn tiene_vnni() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx512vnni") || is_x86_feature_detected!("avxvnni");
    #[cfg(not(target_arch = "x86_64"))]
    true
}

impl Paquete {
    pub fn nombre(self) -> &'static str {
        match self {
            Paquete::Motor => "ONNX Runtime",
            Paquete::Ocria => "OCRia-nano 1.5",
            Paquete::Whistle => "Whistle",
            Paquete::Versor => "VersorMT-EU10",
            Paquete::Cohere => "Cohere Transcribe 2.0 Nano",
            Paquete::Supertonic => "Supertonic 3",
            Paquete::Fondo => "U-2-Netp",
            Paquete::TinyComun | Paquete::Tiny(_) => "TinyASR",
        }
    }

    pub fn carpeta(self, modelos: &Path) -> PathBuf {
        modelos.join(match self {
            Paquete::Motor => "motor",
            Paquete::Ocria => "ocria",
            Paquete::Whistle => "whistle",
            Paquete::Versor => "versormt",
            Paquete::Cohere => "cohere",
            Paquete::Supertonic => "supertonic",
            Paquete::Fondo => "fondo",
            Paquete::TinyComun | Paquete::Tiny(_) => "tinyasr",
        })
    }

    /// Los archivos que hacen falta en este equipo.
    pub fn archivos(self) -> impl Iterator<Item = &'static Archivo> {
        tabla::de(self).iter().filter(|a| a.sirve())
    }

    /// Los que todavía no están. La huella se comprueba al bajarlos; aquí basta el tamaño.
    pub fn faltan(self, modelos: &Path) -> Vec<&'static Archivo> {
        let c = self.carpeta(modelos);
        self.archivos().filter(|a| c.join(a.nombre).metadata().map_or(true, |m| m.len() != a.bytes)).collect()
    }
}

#[path = "modelos.rs"]
mod tabla;
pub(crate) use tabla::TINY;

#[cfg(test)]
mod tests {
    use std::{fs, io::BufReader};

    use super::*;
    use tempfile::TempDir;

    #[test]
    fn los_mensajes_van_y_vuelven() {
        let mut cable = Vec::new();
        let t = Peticion::Traducir { texto: "dos\nlíneas".into(), de: None, a: Some("fr".into()) };
        enviar(&mut cable, &Peticion::SacarTexto, b"\n{png}\n").unwrap();
        enviar(&mut cable, &t, &[]).unwrap();
        let mut de = BufReader::with_capacity(3, &cable[..]);
        assert_eq!(recibir(&mut de).unwrap(), Some((Peticion::SacarTexto, b"\n{png}\n".to_vec())));
        assert_eq!(recibir(&mut de).unwrap(), Some((t, Vec::new())));
        assert_eq!(recibir::<Peticion>(&mut de).unwrap(), None);
    }

    #[test]
    fn los_de_la_captura_tambien() {
        use crate::captura::Quien;
        let con = |idioma: Option<&str>, con| {
            Peticion::Capturar(Captura {
                escucha: Escucha::Ambos,
                con,
                idioma: idioma.map(Into::into),
                tope_s: Some(300),
            })
        };
        let mut cable = Vec::new();
        let pedidas = [con(Some("es"), Transcriptor::Tiny), Peticion::Pausar, Peticion::Reanudar, Peticion::Parar];
        for p in &pedidas {
            enviar(&mut cable, p, &[]).unwrap();
        }
        let mut de = BufReader::new(&cable[..]);
        for p in pedidas {
            assert_eq!(recibir(&mut de).unwrap(), Some((p, vec![])));
        }
        let mut cable = Vec::new();
        let f = Frase { quien: Quien::Microfono, inicio_ms: 1_234, texto: "¿Sí?".into() };
        let dichas = [Respuesta::Grabando, Respuesta::Oido(f), Respuesta::Aviso("ñ".into())];
        for r in &dichas {
            assert!(!r.es_final());
            enviar(&mut cable, r, &[]).unwrap();
        }
        let mut de = BufReader::new(&cable[..]);
        for r in dichas {
            assert_eq!(recibir(&mut de).unwrap(), Some((r, vec![])));
        }
        // Los mismos modelos que para transcribir un archivo.
        use Paquete::*;
        assert_eq!(con(Some("es"), Transcriptor::Tiny).paquetes(), [TinyComun, idiomas::paquete_de("es").unwrap()]);
        assert_eq!(con(None, Transcriptor::Cohere).paquetes(), [Motor, Whistle, Cohere]);
        assert_eq!(Peticion::Parar.paquetes(), []);
    }

    #[test]
    fn un_mensaje_cortado_o_absurdo_es_un_error() {
        for malo in [
            &b"{\"mensaje\":\"SacarTexto\",\"adjunto\":9}\nabc"[..],
            b"{\"mensaje\":\"SacarTexto\",\"adjunto\":99999999999999}\n",
            b"hola\n",
        ] {
            assert!(recibir::<Peticion>(&mut BufReader::new(malo)).is_err());
        }
    }

    #[test]
    fn la_tabla_de_modelos_esta_completa() {
        use Paquete::*;
        let tiny = (0..TINY.len()).map(|i| Tiny(i as u8));
        for p in [Motor, Ocria, Whistle, Versor, Cohere, Supertonic, Fondo, TinyComun].into_iter().chain(tiny) {
            assert!(p.archivos().count() > 0);
            for a in tabla::de(p) {
                let huellas = [Some(a.sha256), a.en_zip.map(|z| z.2)];
                assert!(
                    huellas.into_iter().flatten().all(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())),
                    "{}",
                    a.nombre
                );
                assert!(a.url.starts_with("https://") && !a.url.contains("/main/"), "{}: revisión fija", a.nombre);
                assert!(a.bytes > 0 && !a.nombre.contains(['/', '\\']), "{}", a.nombre);
            }
        }
        assert_eq!((TINY.len(), Tiny(200).archivos().count()), (38, 0));
        // En cada equipo, una sola variante de cada reconocedor.
        assert_eq!(Ocria.archivos().filter(|a| a.nombre.starts_with("rec_latin") && a.vnni.is_some()).count(), 1);
    }

    #[test]
    fn hace_falta_el_paquete_del_idioma() {
        use Paquete::*;
        let pide = |con, idioma: Option<&str>| {
            Peticion::Transcribir { ruta: "a".into(), con, idioma: idioma.map(Into::into) }.paquetes()
        };
        assert_eq!(pide(Transcriptor::Tiny, Some("fr")), [TinyComun, idiomas::paquete_de("de").unwrap()]);
        assert_eq!(pide(Transcriptor::Whistle, None), [Whistle]);
        // Whistle solo hace falta para reconocer el idioma.
        assert_eq!(pide(Transcriptor::Cohere, None), [Motor, Whistle, Cohere]);
        assert_eq!(pide(Transcriptor::Cohere, Some("es")), [Motor, Cohere]);
    }

    #[test]
    fn sabe_que_falta() {
        let d = TempDir::new().unwrap();
        let total = Paquete::Whistle.archivos().count();
        assert_eq!(Paquete::Whistle.faltan(d.path()).len(), total);
        let a = Paquete::Whistle.archivos().next().unwrap();
        let c = Paquete::Whistle.carpeta(d.path());
        fs::create_dir_all(&c).unwrap();
        fs::write(c.join(a.nombre), "a medias").unwrap();
        assert_eq!(Paquete::Whistle.faltan(d.path()).len(), total);
        fs::File::create(c.join(a.nombre)).unwrap().set_len(a.bytes).unwrap();
        assert_eq!(Paquete::Whistle.faltan(d.path()).len(), total - 1);
    }
}
