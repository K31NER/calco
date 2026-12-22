//! Imágenes y audios: cuáles son, vengan de un archivo o de la web.

use std::path::Path;

use anyhow::{Context, Result};
use image::{DynamicImage, ImageDecoder, ImageReader};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medio {
    Imagen,
    Audio,
}

const IMAGENES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp"];
pub(crate) const AUDIOS: &[&str] = &["mp3", "wav", "m4a", "ogg", "opus", "flac", "aac", "wma"];

fn por_extension(e: &str) -> Option<Medio> {
    let en = |l: &[&str]| l.iter().any(|x| x.eq_ignore_ascii_case(e));
    if en(IMAGENES) { Some(Medio::Imagen) } else { en(AUDIOS).then_some(Medio::Audio) }
}

/// Si el archivo es de una imagen que Calco sabe abrir, por su nombre.
pub fn es_imagen(r: &Path) -> bool {
    r.extension().and_then(|e| por_extension(&e.to_string_lossy())) == Some(Medio::Imagen)
}

/// Si un enlace lleva directamente a una imagen o a un audio. No se conecta a nada.
pub fn en_la_web(enlace: &str) -> Option<Medio> {
    let e = enlace.trim();
    let resto = e.strip_prefix("https://").or_else(|| e.strip_prefix("http://"))?;
    if resto.contains(char::is_whitespace) {
        return None;
    }
    let resto = resto.split('#').next()?;
    let (ruta, consulta) = resto.split_once('?').unwrap_or((resto, ""));
    let archivo = ruta.split_once('/')?.1.rsplit('/').next()?;
    let del_nombre = archivo.rsplit_once('.').and_then(|(_, x)| por_extension(x));
    // Algunos sitios lo dicen aparte: «?format=jpg».
    let formato = || {
        let claves = consulta.split('&').filter_map(|p| p.split_once('='));
        claves.filter(|(k, _)| matches!(*k, "format" | "fm")).find_map(|(_, v)| por_extension(v))
    };
    del_nombre.or_else(formato)
}

/// Qué es de verdad, por cómo empieza, y la extensión que le toca.
pub fn reconocer(datos: &[u8]) -> Option<(Medio, &'static str)> {
    use Medio::*;
    let en = |i: usize, t: &[u8]| datos.get(i..).is_some_and(|d| d.starts_with(t));
    Some(match datos {
        _ if en(0, b"\x89PNG\r\n\x1a\n") => (Imagen, "png"),
        _ if en(0, b"\xff\xd8\xff") => (Imagen, "jpg"),
        _ if en(0, b"RIFF") && en(8, b"WEBP") => (Imagen, "webp"),
        _ if en(0, b"GIF8") => (Imagen, "gif"),
        _ if en(0, b"BM") => (Imagen, "bmp"),
        _ if en(0, b"RIFF") && en(8, b"WAVE") => (Audio, "wav"),
        _ if en(0, b"OggS") => (Audio, "ogg"),
        _ if en(0, b"fLaC") => (Audio, "flac"),
        _ if en(0, b"ID3") => (Audio, "mp3"),
        _ if [&b"M4A"[..], b"M4B", b"mp4", b"iso", b"dash"].iter().any(|m| en(4, b"ftyp") && en(8, m)) => {
            (Audio, "m4a")
        }
        // Sin cabecera, cada trozo empieza con once unos. Las dos marcas de capa a cero son de AAC.
        [0xff, b, ..] if b & 0xf6 == 0xf0 => (Audio, "aac"),
        [0xff, b, ..] if b & 0xe0 == 0xe0 && b & 0x06 != 0 => (Audio, "mp3"),
        _ => return None,
    })
}

/// Abre una imagen de cualquier formato admitido, derecha aunque la cámara la guardara girada.
pub fn abrir_imagen(datos: &[u8]) -> Result<DynamicImage> {
    let lector = ImageReader::new(std::io::Cursor::new(datos)).with_guessed_format()?;
    let mut d = lector.into_decoder().context("imagen ilegible")?;
    let giro = d.orientation().context("imagen ilegible")?;
    let mut i = DynamicImage::from_decoder(d).context("imagen ilegible")?;
    i.apply_orientation(giro);
    Ok(i)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn reconoce_las_direcciones_de_imagenes_y_audios() {
        for u in [
            "https://a.com/x/foto.JPG",
            " https://a.com/foto.webp?w=300#arriba \n",
            "https://pbs.twimg.com/media/Gx1?format=jpg&name=large",
            "http://localhost:3000/a.b/c.png",
        ] {
            assert_eq!(en_la_web(u), Some(Medio::Imagen), "{u}");
        }
        for u in ["https://a.com/episodio%201.mp3", "https://upload.wikimedia.org/a/a1/Tono.ogg?download"] {
            assert_eq!(en_la_web(u), Some(Medio::Audio), "{u}");
        }
        for u in [
            "https://a.com",
            "https://radio.mp3",
            "https://a.com/foto.jpg/comentarios",
            "https://a.com/ver?archivo=foto.jpg",
            "https://a.com/dibujo.svg",
            "ftp://a.com/a.png",
            "mira https://a.com/a.png",
            "foto.png",
            "",
        ] {
            assert_eq!(en_la_web(u), None, "{u}");
        }
    }

    #[test]
    fn reconoce_un_medio_por_su_contenido() {
        type Caso = (&'static [u8], Option<(Medio, &'static str)>);
        let casos: [Caso; 11] = [
            (b"\x89PNG\r\n\x1a\n....", Some((Medio::Imagen, "png"))),
            (b"\xff\xd8\xff\xe0....", Some((Medio::Imagen, "jpg"))),
            (b"RIFF\x10\0\0\0WEBPVP8 ", Some((Medio::Imagen, "webp"))),
            (b"GIF89a......", Some((Medio::Imagen, "gif"))),
            (b"RIFF\x10\0\0\0WAVEfmt ", Some((Medio::Audio, "wav"))),
            (b"ID3\x04........", Some((Medio::Audio, "mp3"))),
            (b"\xff\xfb\x90\x00....", Some((Medio::Audio, "mp3"))),
            (b"OggS\0.......", Some((Medio::Audio, "ogg"))),
            (b"\0\0\0\x20ftypM4A \0\0", Some((Medio::Audio, "m4a"))),
            (b"\0\0\0\x20ftypavif\0\0", None),
            (b"<!doctype html><html>", None),
        ];
        for (b, r) in casos {
            assert_eq!(reconocer(b), r, "{}", String::from_utf8_lossy(b));
        }
        assert_eq!(reconocer(b""), None);
    }

    #[test]
    fn abre_los_formatos_corrientes() {
        for f in [image::ImageFormat::Png, image::ImageFormat::Jpeg, image::ImageFormat::WebP, image::ImageFormat::Gif]
        {
            let mut b = Cursor::new(Vec::new());
            DynamicImage::new_rgb8(6, 4).write_to(&mut b, f).unwrap();
            let i = abrir_imagen(b.get_ref()).unwrap();
            assert_eq!((i.width(), i.height()), (6, 4), "{f:?}");
        }
        assert!(abrir_imagen(b"nada").is_err());
    }

    /// Las cámaras guardan la foto tumbada y apuntan cómo girarla.
    #[test]
    fn endereza_las_fotos_del_movil() {
        let mut b = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(6, 4).write_to(&mut b, image::ImageFormat::Jpeg).unwrap();
        let mut j = b.into_inner();
        let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        j.splice(2..2, exif.iter().copied());
        let i = abrir_imagen(&j).unwrap();
        assert_eq!((i.width(), i.height()), (4, 6));
    }
}
