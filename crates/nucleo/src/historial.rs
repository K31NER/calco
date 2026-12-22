//! Lo copiado, en SQLite. Las imágenes van aparte, en la carpeta `imagenes`.

use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior, ffi, params};
use sha2::{Digest, Sha256};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    medio::{abrir_imagen, es_imagen},
    tipo::{MAX_IMAGEN, Nuevo, Tipo, cabe, clasificar},
};

const BASE: &str = "calco.db";
const IMAGENES: &str = "imagenes";
const ANCHO_MINIATURA: u32 = 148;
/// Lo que la lista trae de cada texto: sobra para una fila y su detalle.
const RECORTE: u32 = 2000;

#[derive(Debug, Clone, PartialEq)]
pub struct Elemento {
    pub id: i64,
    pub tipo: Tipo,
    pub texto: String,
    pub html: Option<String>,
    pub imagen: Option<PathBuf>,
    pub miniatura: Option<PathBuf>,
    pub medidas: Option<(u32, u32)>,
    pub rutas: Vec<PathBuf>,
    pub fijado: bool,
    /// Milisegundos desde 1970.
    pub copiado: i64,
}

#[derive(Debug, PartialEq)]
pub enum Apertura {
    Normal,
    /// El archivo estaba dañado: se apartó con otro nombre y se empezó uno nuevo.
    Recuperada {
        apartada: PathBuf,
    },
}

pub struct Historial {
    con: Connection,
    imagenes: PathBuf,
}

impl Historial {
    pub fn abrir(carpeta: &Path) -> Result<(Historial, Apertura)> {
        let imagenes = carpeta.join(IMAGENES);
        fs::create_dir_all(&imagenes).with_context(|| format!("no se pudo crear {}", imagenes.display()))?;
        let base = carpeta.join(BASE);
        match conectar(&base) {
            Ok(con) => Ok((Historial { con, imagenes }, Apertura::Normal)),
            // Solo si el contenido está roto. Bloqueada o sin permiso no es dañada.
            Err(e) if danada(&e) => {
                let apartada = apartar(&base)?;
                Ok((Historial { con: conectar(&base)?, imagenes }, Apertura::Recuperada { apartada }))
            }
            Err(e) => Err(e).context("no se pudo abrir el historial"),
        }
    }

    /// Guarda lo copiado. Si ya estaba, lo sube al principio. `None` si no cabe.
    pub fn agregar(&mut self, n: Nuevo, ahora: i64) -> Result<Option<i64>> {
        let mini = miniatura(&n)?;
        self.agregar_con(n, mini, ahora)
    }

    /// Como [`Historial::agregar`], con la miniatura ya hecha en otro hilo por [`miniatura`].
    pub fn agregar_con(&mut self, n: Nuevo, mini: Option<Miniatura>, ahora: i64) -> Result<Option<i64>> {
        if !cabe(&n) {
            return Ok(None);
        }
        let huella = huella(&n);
        let ya = self
            .con
            .query_row(
                "UPDATE elementos SET copiado = ?2 WHERE huella = ?1 RETURNING id",
                params![huella, ahora],
                |f| f.get(0),
            )
            .optional()?;
        if let Some(id) = ya {
            // El archivo puede haber cambiado desde la otra vez.
            if let (Nuevo::Archivos(_), Some(m)) = (&n, &mini) {
                let nombre = self.guardar_imagen(&huella, None, &m.png)?;
                self.con.execute(
                    "UPDATE elementos SET imagen = ?2, ancho = ?3, alto = ?4 WHERE id = ?1",
                    params![id, nombre, m.medidas.0, m.medidas.1],
                )?;
            }
            return Ok(ya);
        }
        let tipo = numero(clasificar(&n));
        let (mut texto, mut html, mut imagen, mut medidas, mut rutas) = (String::new(), None, None, None, Vec::new());
        match n {
            Nuevo::Texto(t) => texto = t,
            Nuevo::Html { html: h, texto: t } => (texto, html) = (t, Some(h)),
            Nuevo::Imagen { png, ancho, alto } => {
                imagen = Some(self.guardar_imagen(&huella, Some(&png), &mini.context("falta la miniatura")?.png)?);
                medidas = Some((ancho, alto));
            }
            Nuevo::Archivos(r) => {
                if let Some(m) = mini {
                    imagen = Some(self.guardar_imagen(&huella, None, &m.png)?);
                    medidas = Some(m.medidas);
                }
                rutas = r.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                let nombres = r.iter().map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy());
                texto = nombres.collect::<Vec<_>>().join("\n");
            }
        }
        let puesto = self.con.query_row(
            "INSERT INTO elementos (huella, tipo, texto, html, buscable, imagen, ancho, alto, rutas, copiado)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10) RETURNING id",
            params![
                huella,
                tipo,
                texto,
                html,
                if tipo == numero(Tipo::Imagen) { "imagen captura".into() } else { plano(&texto) },
                imagen,
                medidas.map(|m| m.0),
                medidas.map(|m| m.1),
                serde_json::to_string(&rutas)?,
                ahora
            ],
            |f| f.get(0),
        );
        if puesto.is_err() {
            self.quitar_archivos(imagen.as_slice());
        }
        Ok(Some(puesto?))
    }

    /// Fijados primero y, en cada grupo, lo más reciente antes. Los textos vienen
    /// recortados y sin HTML: para tenerlo todo está [`Historial::elemento`].
    pub fn lista(&self, busca: &str, limite: usize) -> Result<Vec<Elemento>> {
        let mut c = self.con.prepare_cached(
            "SELECT id, tipo, substr(texto, 1, ?3), NULL, imagen, ancho, alto, rutas, fijado, copiado FROM elementos
             WHERE ?1 = '' OR instr(buscable, ?1) > 0
             ORDER BY fijado DESC, copiado DESC, id DESC LIMIT ?2",
        )?;
        let limite = i64::try_from(limite).unwrap_or(i64::MAX);
        let filas = c.query_map(params![plano(busca.trim()), limite, RECORTE], |f| self.leer(f))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    pub fn elemento(&self, id: i64) -> Result<Option<Elemento>> {
        let consulta =
            "SELECT id, tipo, texto, html, imagen, ancho, alto, rutas, fijado, copiado FROM elementos WHERE id = ?1";
        Ok(self.con.query_row(consulta, [id], |f| self.leer(f)).optional()?)
    }

    /// Lo que ya se sacó de un elemento: su traducción, su transcripción…
    pub fn resultado(&self, id: i64, que: &str) -> Result<Option<String>> {
        let consulta = "SELECT texto FROM resultados WHERE elemento = ?1 AND que = ?2";
        Ok(self.con.query_row(consulta, params![id, que], |f| f.get(0)).optional()?)
    }

    /// Lo guarda para no repetir el trabajo. Si el elemento ya no está, no hace nada.
    pub fn guardar_resultado(&mut self, id: i64, que: &str, texto: &str) -> Result<()> {
        self.con.execute(
            "INSERT OR REPLACE INTO resultados (elemento, que, texto) SELECT id, ?2, ?3 FROM elementos WHERE id = ?1",
            params![id, que, texto],
        )?;
        Ok(())
    }

    pub fn fijar(&mut self, id: i64, fijado: bool) -> Result<()> {
        self.con.execute("UPDATE elementos SET fijado = ?2 WHERE id = ?1", params![id, fijado])?;
        Ok(())
    }

    pub fn borrar(&mut self, id: i64) -> Result<()> {
        self.borrar_donde("id = ?1", id)?;
        Ok(())
    }

    /// Borra lo copiado antes de `limite`, salvo lo fijado. Devuelve cuántos.
    pub fn borrar_antes_de(&mut self, limite: i64) -> Result<usize> {
        self.borrar_donde("fijado = 0 AND copiado < ?1", limite)
    }

    /// Borra todo salvo lo fijado. Devuelve cuántos.
    pub fn vaciar(&mut self) -> Result<usize> {
        self.borrar_donde("fijado = ?1", 0)
    }

    fn borrar_donde(&mut self, donde: &str, valor: i64) -> Result<usize> {
        let imagenes: Vec<Option<String>> = self
            .con
            .prepare(&format!("DELETE FROM elementos WHERE {donde} RETURNING imagen"))?
            .query_map([valor], |f| f.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for i in &imagenes {
            self.quitar_archivos(i.as_slice());
        }
        if !imagenes.is_empty() {
            // Lo borrado seguiría legible en el registro de cambios. Si otro programa lo
            // tiene en uso, se vaciará la próxima vez.
            let _ = self.con.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        Ok(imagenes.len())
    }

    /// Guarda la miniatura y, si no es ya un archivo del usuario, el PNG. Devuelve el nombre común de los dos archivos.
    fn guardar_imagen(&self, huella: &[u8], png: Option<&[u8]>, mini: &[u8]) -> Result<String> {
        let nombre: String = huella.iter().take(16).map(|b| format!("{b:02x}")).collect();
        let (ruta, ruta_mini) = self.archivos(&nombre);
        let hecho = png.map_or(Ok(()), |p| fs::write(&ruta, p)).and_then(|()| fs::write(&ruta_mini, mini));
        if hecho.is_err() {
            self.quitar_archivos(std::slice::from_ref(&nombre));
        }
        hecho.context("no se pudo guardar la imagen")?;
        Ok(nombre)
    }

    fn archivos(&self, nombre: &str) -> (PathBuf, PathBuf) {
        (self.imagenes.join(format!("{nombre}.png")), self.imagenes.join(format!("{nombre}.mini.png")))
    }

    fn quitar_archivos(&self, nombres: &[String]) {
        for n in nombres {
            let (a, b) = self.archivos(n);
            // Si ya no están, no hay nada que hacer.
            let _ = fs::remove_file(a);
            let _ = fs::remove_file(b);
        }
    }

    fn leer(&self, f: &Row) -> rusqlite::Result<Elemento> {
        let archivos = f.get::<_, Option<String>>(4)?.map(|n| self.archivos(&n));
        let (imagen, miniatura) = archivos.unzip();
        let rutas: String = f.get(7)?;
        let rutas: Vec<PathBuf> = serde_json::from_str(&rutas).unwrap_or_default();
        Ok(Elemento {
            id: f.get(0)?,
            tipo: tipo_de(f.get(1)?),
            texto: f.get(2)?,
            html: f.get(3)?,
            // De un archivo del usuario solo se guarda la miniatura.
            imagen: imagen.filter(|_| rutas.is_empty()),
            miniatura,
            medidas: f.get::<_, Option<u32>>(5)?.zip(f.get(6)?),
            rutas,
            fijado: f.get(8)?,
            copiado: f.get(9)?,
        })
    }
}

pub struct Miniatura {
    pub png: Vec<u8>,
    /// De la imagen original.
    pub medidas: (u32, u32),
}

/// La miniatura de una imagen; `None` si no es una imagen o es demasiado grande.
/// Tarda: mejor fuera del hilo de la ventana.
pub fn miniatura(n: &Nuevo) -> Result<Option<Miniatura>> {
    let grande = match n {
        Nuevo::Imagen { png, .. } if cabe(n) => abrir_imagen(png)?,
        Nuevo::Archivos(r) => match &r[..] {
            [r] if es_imagen(r) && r.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_IMAGEN as u64) => {
                // Un archivo que no se deja abrir se guarda igual, sin miniatura.
                let Some(i) = fs::read(r).ok().and_then(|b| abrir_imagen(&b).ok()) else { return Ok(None) };
                i
            }
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    let medidas = (grande.width(), grande.height());
    let alto =
        (u64::from(grande.height()) * u64::from(ANCHO_MINIATURA) / u64::from(grande.width().max(1))).clamp(1, 600);
    let mini = if grande.width() > ANCHO_MINIATURA { grande.thumbnail(ANCHO_MINIATURA, alto as u32) } else { grande };
    let mut b = Cursor::new(Vec::new());
    mini.write_to(&mut b, image::ImageFormat::Png)?;
    Ok(Some(Miniatura { png: b.into_inner(), medidas }))
}

fn conectar(base: &Path) -> rusqlite::Result<Connection> {
    let mut con = Connection::open(base)?;
    con.busy_timeout(Duration::from_secs(1))?;
    // Al abrir solo se lee la cabecera. Un daño más adentro haría fallar cada operación.
    let estado: String = con.query_row("PRAGMA quick_check(1)", [], |f| f.get(0))?;
    if estado != "ok" {
        return Err(rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_CORRUPT), Some(estado)));
    }
    // secure_delete: lo borrado se sobrescribe, no queda en las páginas libres.
    con.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA secure_delete = ON;
         PRAGMA foreign_keys = ON;",
    )?;
    let t = con.transaction_with_behavior(TransactionBehavior::Immediate)?;
    t.execute_batch(
        "CREATE TABLE IF NOT EXISTS elementos (
            id INTEGER PRIMARY KEY,
            huella BLOB NOT NULL UNIQUE,
            tipo INTEGER NOT NULL,
            texto TEXT NOT NULL,
            html TEXT,
            buscable TEXT NOT NULL,
            imagen TEXT,
            ancho INTEGER,
            alto INTEGER,
            rutas TEXT NOT NULL,
            fijado INTEGER NOT NULL DEFAULT 0,
            copiado INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS resultados (
            elemento INTEGER NOT NULL REFERENCES elementos (id) ON DELETE CASCADE,
            que TEXT NOT NULL,
            texto TEXT NOT NULL,
            PRIMARY KEY (elemento, que)
        );
        CREATE INDEX IF NOT EXISTS orden ON elementos (fijado DESC, copiado DESC, id DESC);
        PRAGMA user_version = 1;",
    )?;
    t.commit()?;
    Ok(con)
}

fn danada(e: &rusqlite::Error) -> bool {
    matches!(e.sqlite_error_code(), Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt))
}

/// Cambia de nombre un archivo dañado y sus auxiliares, sin pisar otro anterior.
pub(crate) fn apartar(base: &Path) -> Result<PathBuf> {
    let con = |sufijo: &str, n: u32| {
        let mut nombre = base.as_os_str().to_owned();
        nombre.push(sufijo);
        if n > 0 {
            nombre.push(format!(".danada-{n}"));
        }
        PathBuf::from(nombre)
    };
    let n = (1..).find(|n| !con("", *n).exists()).unwrap_or(1);
    fs::rename(base, con("", n)).context("no se pudo apartar el archivo dañado")?;
    for s in ["-wal", "-shm"] {
        if con(s, 0).exists() {
            fs::rename(con(s, 0), con(s, n)).context("no se pudo apartar el archivo dañado")?;
        }
    }
    Ok(con("", n))
}

fn huella(n: &Nuevo) -> Vec<u8> {
    let mut h = Sha256::new();
    match n {
        Nuevo::Texto(t) => {
            h.update(b"t");
            h.update(t);
        }
        Nuevo::Html { html, texto } => {
            h.update(b"h");
            h.update((html.len() as u64).to_le_bytes());
            h.update(html);
            h.update(texto);
        }
        Nuevo::Imagen { png, .. } => {
            h.update(b"i");
            h.update(png);
        }
        Nuevo::Archivos(r) => {
            h.update(b"a");
            for p in r {
                h.update(p.to_string_lossy().as_bytes());
                h.update([0]);
            }
        }
    }
    h.finalize().to_vec()
}

/// En minúsculas y sin tildes, para buscar.
/// Sin tildes ni mayúsculas, para buscar.
pub(crate) fn plano(t: &str) -> String {
    t.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

const TIPOS: [Tipo; 7] =
    [Tipo::Texto, Tipo::Comando, Tipo::Enlace, Tipo::Html, Tipo::Imagen, Tipo::Audio, Tipo::Archivo];

/// El número que se guarda en la base: no cambiar el orden de `TIPOS`.
fn numero(t: Tipo) -> i64 {
    TIPOS.iter().position(|x| *x == t).unwrap_or(0) as i64
}

fn tipo_de(n: i64) -> Tipo {
    usize::try_from(n).ok().and_then(|n| TIPOS.get(n).copied()).unwrap_or(Tipo::Texto)
}
