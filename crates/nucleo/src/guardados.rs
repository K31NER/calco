//! Lo que el usuario guarda para siempre: textos en carpetas, en `guardados.json`.
//!
//! Va aparte del historial: así lo que no caduca no comparte archivo con lo que se borra a
//! todas horas, y se puede leer y copiar a mano.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    Apertura, MAX_TEXTO, archivo,
    historial::{apartar, plano},
};

const ARCHIVO: &str = "guardados.json";
const COPIAS: &str = "copias";
const CUANTAS_COPIAS: usize = 7;
const NIVELES: usize = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Carpeta {
    pub id: u32,
    pub nombre: String,
    /// Posición en la paleta.
    pub color: u8,
    pub icono: String,
    #[serde(default)]
    pub carpetas: Vec<Carpeta>,
    #[serde(default)]
    pub textos: Vec<Texto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Texto {
    pub id: u32,
    pub titulo: String,
    pub contenido: String,
}

impl Texto {
    /// El título o, si no tiene, la primera línea.
    pub fn nombre(&self) -> &str {
        if self.titulo.is_empty() { self.contenido.trim().lines().next().unwrap_or_default() } else { &self.titulo }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Datos {
    /// El último número usado. No se reutilizan.
    ultimo: u32,
    /// La carpeta donde se guardó lo último.
    ultima_carpeta: Option<u32>,
    carpetas: Vec<Carpeta>,
}

pub struct Guardados {
    carpeta: PathBuf,
    datos: Datos,
}

impl Guardados {
    /// Si el archivo está dañado, se aparta y vuelve la copia buena más reciente.
    pub fn abrir(carpeta: &Path) -> Result<(Guardados, Apertura)> {
        fs::create_dir_all(carpeta).with_context(|| format!("no se pudo crear {}", carpeta.display()))?;
        let ruta = carpeta.join(ARCHIVO);
        let mut g = Guardados { carpeta: carpeta.into(), datos: Datos::default() };
        let Some(b) = archivo::leer(&ruta).context("no se pudieron leer los guardados")? else {
            return Ok((g, Apertura::Normal));
        };
        if let Ok(datos) = serde_json::from_slice(&b) {
            g.datos = datos;
            return Ok((g, Apertura::Normal));
        }
        let apartada = apartar(&ruta)?;
        let buena = g.copias().iter().rev().find_map(|c| serde_json::from_slice(&fs::read(c).ok()?).ok());
        if let Some(datos) = buena {
            g.cambiar(|d| {
                *d = datos;
                Ok(())
            })?;
        }
        Ok((g, Apertura::Recuperada { apartada }))
    }

    pub fn raiz(&self) -> &[Carpeta] {
        &self.datos.carpetas
    }

    pub fn ultima(&self) -> Option<u32> {
        self.datos.ultima_carpeta.filter(|id| self.carpeta(*id).is_some())
    }

    pub fn carpeta(&self, id: u32) -> Option<&Carpeta> {
        self.camino(id).pop()
    }

    /// Los nombres desde la raíz hasta la carpeta, incluida.
    pub fn ruta(&self, id: u32) -> Vec<&str> {
        self.camino(id).into_iter().map(|c| c.nombre.as_str()).collect()
    }

    /// La carpeta que contiene a esta.
    pub fn madre(&self, id: u32) -> Option<u32> {
        self.camino(id).iter().rev().nth(1).map(|c| c.id)
    }

    /// El texto y la carpeta en la que está.
    pub fn texto(&self, id: u32) -> Option<(&Texto, u32)> {
        self.todas().into_iter().find_map(|c| c.textos.iter().find(|t| t.id == id).map(|t| (t, c.id)))
    }

    /// Todas las carpetas, cada una seguida de las suyas.
    pub fn todas(&self) -> Vec<&Carpeta> {
        fn juntar<'a>(l: &'a [Carpeta], v: &mut Vec<&'a Carpeta>) {
            for c in l {
                v.push(c);
                juntar(&c.carpetas, v);
            }
        }
        let mut v = Vec::new();
        juntar(&self.datos.carpetas, &mut v);
        v
    }

    /// Los textos de una carpeta y de todas las que contiene.
    pub fn cuantos(&self, id: u32) -> usize {
        fn contar(c: &Carpeta) -> usize {
            c.textos.len() + c.carpetas.iter().map(contar).sum::<usize>()
        }
        self.carpeta(id).map_or(0, contar)
    }

    pub fn admite_carpetas(&self, madre: Option<u32>) -> bool {
        madre.is_none_or(|m| (1..NIVELES).contains(&self.camino(m).len()))
    }

    /// Los textos en los que aparece cada palabra, con la carpeta de cada uno. Cuentan el
    /// título, el contenido y los nombres de las carpetas.
    pub fn buscar(&self, busca: &str) -> Vec<(&Texto, u32)> {
        let busca = plano(busca);
        let palabras: Vec<&str> = busca.split_whitespace().collect();
        let mut v = Vec::new();
        for c in self.todas() {
            let ruta = plano(&self.ruta(c.id).join(" "));
            for t in &c.textos {
                let propio = plano(&format!("{}\n{}", t.titulo, t.contenido));
                if palabras.iter().all(|p| propio.contains(p) || ruta.contains(p)) {
                    v.push((t, c.id));
                }
            }
        }
        v
    }

    pub fn crear_carpeta(&mut self, madre: Option<u32>, nombre: &str, color: u8, icono: &str) -> Result<u32> {
        ensure!(self.admite_carpetas(madre), "no caben más niveles de carpetas");
        let nombre = con_nombre(nombre)?;
        self.cambiar(|d| {
            d.ultimo += 1;
            let c =
                Carpeta { id: d.ultimo, nombre, color, icono: icono.into(), carpetas: Vec::new(), textos: Vec::new() };
            match madre {
                Some(m) => hallar(&mut d.carpetas, m)?.carpetas.push(c),
                None => d.carpetas.push(c),
            }
            Ok(d.ultimo)
        })
    }

    pub fn editar_carpeta(&mut self, id: u32, nombre: &str, color: u8, icono: &str) -> Result<()> {
        let nombre = con_nombre(nombre)?;
        self.cambiar(|d| {
            let c = hallar(&mut d.carpetas, id)?;
            (c.nombre, c.color, c.icono) = (nombre, color, icono.into());
            Ok(())
        })
    }

    /// Borra la carpeta con todo lo que contiene.
    pub fn borrar_carpeta(&mut self, id: u32) -> Result<()> {
        fn quitar(l: &mut Vec<Carpeta>, id: u32) {
            l.retain(|c| c.id != id);
            l.iter_mut().for_each(|c| quitar(&mut c.carpetas, id));
        }
        self.cambiar(|d| {
            quitar(&mut d.carpetas, id);
            Ok(())
        })
    }

    pub fn poner_texto(&mut self, carpeta: u32, titulo: &str, contenido: &str) -> Result<u32> {
        con_contenido(contenido)?;
        self.cambiar(|d| {
            d.ultimo += 1;
            let t = Texto { id: d.ultimo, titulo: titulo.trim().into(), contenido: contenido.into() };
            hallar(&mut d.carpetas, carpeta)?.textos.push(t);
            d.ultima_carpeta = Some(carpeta);
            Ok(d.ultimo)
        })
    }

    pub fn editar_texto(&mut self, id: u32, titulo: &str, contenido: &str) -> Result<()> {
        con_contenido(contenido)?;
        let donde = self.texto(id).context("ese texto ya no está")?.1;
        self.cambiar(|d| {
            for t in hallar(&mut d.carpetas, donde)?.textos.iter_mut().filter(|t| t.id == id) {
                (t.titulo, t.contenido) = (titulo.trim().into(), contenido.into());
            }
            Ok(())
        })
    }

    pub fn mover_texto(&mut self, id: u32, a: u32) -> Result<()> {
        let (t, donde) = self.texto(id).context("ese texto ya no está")?;
        let t = t.clone();
        self.cambiar(|d| {
            hallar(&mut d.carpetas, donde)?.textos.retain(|t| t.id != id);
            hallar(&mut d.carpetas, a)?.textos.push(t);
            Ok(())
        })
    }

    pub fn borrar_texto(&mut self, id: u32) -> Result<()> {
        let donde = self.texto(id).context("ese texto ya no está")?.1;
        self.cambiar(|d| {
            hallar(&mut d.carpetas, donde)?.textos.retain(|t| t.id != id);
            Ok(())
        })
    }

    /// Deja una copia por día y borra las que pasen de siete.
    pub fn copia_del_dia(&self, ahora: i64) -> Result<()> {
        if self.datos.carpetas.is_empty() {
            return Ok(());
        }
        let carpeta = self.carpeta.join(COPIAS);
        fs::create_dir_all(&carpeta).context("no se pudo crear la carpeta de copias")?;
        let copia = carpeta.join(format!("guardados-{}.json", fecha(ahora)));
        if !copia.exists() {
            archivo::escribir(&copia, &serde_json::to_vec_pretty(&self.datos)?).context("no se pudo hacer la copia")?;
        }
        let copias = self.copias();
        for vieja in copias.iter().take(copias.len().saturating_sub(CUANTAS_COPIAS)) {
            fs::remove_file(vieja).context("no se pudo borrar una copia vieja")?;
        }
        Ok(())
    }

    /// De la más vieja a la más nueva: la fecha va en el nombre.
    fn copias(&self) -> Vec<PathBuf> {
        let es_copia = |p: &PathBuf| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            n.starts_with("guardados-") && n.ends_with(".json")
        };
        let mut v: Vec<PathBuf> = fs::read_dir(self.carpeta.join(COPIAS))
            .map(|d| d.flatten().map(|e| e.path()).filter(es_copia).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    fn camino(&self, id: u32) -> Vec<&Carpeta> {
        fn seguir<'a>(l: &'a [Carpeta], id: u32, v: &mut Vec<&'a Carpeta>) -> bool {
            for c in l {
                v.push(c);
                if c.id == id || seguir(&c.carpetas, id, v) {
                    return true;
                }
                v.pop();
            }
            false
        }
        let mut v = Vec::new();
        seguir(&self.datos.carpetas, id, &mut v);
        v
    }

    /// Cambia una copia, la escribe y solo entonces la da por buena.
    fn cambiar<T>(&mut self, f: impl FnOnce(&mut Datos) -> Result<T>) -> Result<T> {
        let mut d = self.datos.clone();
        let r = f(&mut d)?;
        archivo::escribir(&self.carpeta.join(ARCHIVO), &serde_json::to_vec_pretty(&d)?)
            .context("no se pudo guardar")?;
        self.datos = d;
        Ok(r)
    }
}

fn hallar(l: &mut [Carpeta], id: u32) -> Result<&mut Carpeta> {
    fn buscar(l: &mut [Carpeta], id: u32) -> Option<&mut Carpeta> {
        l.iter_mut().find_map(|c| if c.id == id { Some(c) } else { buscar(&mut c.carpetas, id) })
    }
    buscar(l, id).context("esa carpeta ya no está")
}

fn con_nombre(n: &str) -> Result<String> {
    let n = n.trim();
    ensure!(!n.is_empty(), "escribe un nombre para la carpeta");
    Ok(n.into())
}

fn con_contenido(t: &str) -> Result<()> {
    ensure!(!t.trim().is_empty(), "el texto está vacío");
    ensure!(t.len() <= MAX_TEXTO, "ese texto es demasiado largo para guardarlo");
    Ok(())
}

/// Año, mes y día, en hora universal.
fn fecha(ms: i64) -> String {
    // Algoritmo de Howard Hinnant, con los años empezando en marzo.
    let z = ms.div_euclid(24 * 60 * 60 * 1000) + 719_468;
    let era = z.div_euclid(146_097);
    let d = z.rem_euclid(146_097);
    let a = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let dia = d - (365 * a + a / 4 - a / 100);
    let m = (5 * dia + 2) / 153;
    let mes = if m < 10 { m + 3 } else { m - 9 };
    let ano = a + era * 400 + i64::from(mes <= 2);
    format!("{ano:04}-{mes:02}-{:02}", dia - (153 * m + 2) / 5 + 1)
}
