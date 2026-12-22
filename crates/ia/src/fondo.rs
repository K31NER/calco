//! Quita el fondo de una imagen: por color si es un dibujo sobre fondo liso, y si no, con U-2-Netp.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use image::{GrayImage, Luma, Rgb, RgbImage, RgbaImage, imageops::FilterType};
use ort::{session::Session, value::Tensor};

/// El lado de la imagen que ve el modelo.
const LADO: u32 = 320;

pub struct Recortador(Session);

impl Recortador {
    /// Con ONNX Runtime ya cargado.
    pub fn abrir(dir: &Path) -> Result<Recortador> {
        Ok(Recortador(crate::sesion(&dir.join("u2netp.onnx"))?))
    }

    /// Deja `<nombre>.png` en la carpeta, sin pisar nada.
    pub fn quitar(&mut self, datos: &[u8], carpeta: &Path, nombre: &str) -> Result<PathBuf> {
        let i = calco_nucleo::abrir_imagen(datos).context("no se pudo leer la imagen")?.into_rgba8();
        let borde: Vec<_> = borde(&i).collect();
        let vacios = borde.iter().filter(|p| p[3] < 128).count();
        ensure!(vacios * 2 < borde.len(), "Esa imagen ya tiene el fondo transparente");
        let sin = match fondo_de_dibujo(&i) {
            Some(f) => por_color(i, f),
            None => {
                let mascara = self.mascara(&i)?;
                recortar(i, &mascara)
            }
        };
        let (ruta, mut f) = crate::traer::sin_pisar(carpeta, nombre, "png")?;
        if let Err(e) = sin.write_to(&mut f, image::ImageFormat::Png) {
            drop(f);
            let _ = std::fs::remove_file(&ruta);
            return Err(e).context("No se pudo guardar. ¿Hay espacio en el disco?");
        }
        Ok(ruta)
    }

    /// Cuánto se queda de cada punto, en pequeño.
    fn mascara(&mut self, i: &RgbaImage) -> Result<GrayImage> {
        let rgb = RgbImage::from_fn(i.width(), i.height(), |x, y| Rgb(sobre_blanco(i.get_pixel(x, y).0)));
        let p = image::imageops::resize(&rgb, LADO, LADO, FilterType::Triangle);
        let (media, desvio) = ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
        let x: Vec<f32> =
            (0..3).flat_map(|c| p.pixels().map(move |p| (f32::from(p.0[c]) / 255.0 - media[c]) / desvio[c])).collect();
        let x = Tensor::from_array(([1usize, 3, LADO as usize, LADO as usize], x))?;
        let y = self.0.run(ort::inputs![x])?;
        let (_, y) = y[0].try_extract_tensor::<f32>()?;
        ensure!(y.len() == (LADO * LADO) as usize, "el modelo respondió algo inesperado");
        let (min, max) = y.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        ensure!(max > 0.3, "No se distingue qué separar del fondo");
        // Lo casi seguro, seguro: así no queda un velo.
        let v = |k: usize| (((y[k] - min) / (max - min) - 0.1) / 0.8).clamp(0.0, 1.0);
        Ok(GrayImage::from_fn(LADO, LADO, |x, z| Luma([(v((z * LADO + x) as usize) * 255.0) as u8])))
    }
}

fn borde(i: &RgbaImage) -> impl Iterator<Item = [u8; 4]> {
    let (w, h) = i.dimensions();
    let filas = (0..w).flat_map(move |x| [(x, 0), (x, h - 1)]);
    filas.chain((0..h).flat_map(move |y| [(0, y), (w - 1, y)])).map(|(x, y)| i.get_pixel(x, y).0)
}

fn sobre_blanco([r, g, b, a]: [u8; 4]) -> [u8; 3] {
    [r, g, b].map(|c| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8)
}

/// Lo que se separan dos colores, en el canal que más.
fn lejos(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0)
}

/// El color del fondo, si el borde es liso y dentro hay sobre todo colores planos: un logo, un
/// texto o una captura. Con una foto sobre fondo blanco, el color se llevaría también sus brillos.
fn fondo_de_dibujo(i: &RgbaImage) -> Option<[u8; 3]> {
    let borde: Vec<_> = borde(i).map(sobre_blanco).collect();
    let fondo = [0, 1, 2].map(|c| {
        let mut v: Vec<_> = borde.iter().map(|p| p[c]).collect();
        v.sort_unstable();
        v[v.len() / 2]
    });
    let lisos = borde.iter().filter(|p| lejos(**p, fondo) <= 6).count();
    if lisos * 100 < borde.len() * 97 {
        return None;
    }
    let (mut dentro, mut planos) = (0u64, 0u64);
    for fila in i.rows() {
        let mut antes = None;
        for p in fila.map(|p| sobre_blanco(p.0)) {
            if lejos(p, fondo) > 24 {
                dentro += 1;
                planos += u64::from(antes.is_some_and(|a| lejos(a, p) <= 2));
            }
            antes = Some(p);
        }
    }
    (dentro > 0 && planos * 2 > dentro).then_some(fondo)
}

/// Quita un color. Los bordes suavizados quedan a medias y sin restos de él.
fn por_color(mut i: RgbaImage, fondo: [u8; 3]) -> RgbaImage {
    for p in i.pixels_mut() {
        let c = sobre_blanco(p.0);
        let a = ((f32::from(lejos(c, fondo)) - 6.0) / 42.0).clamp(0.0, 1.0);
        let limpio = |k: usize| {
            let f = f32::from(fondo[k]);
            if a > 0.0 { (f + (f32::from(c[k]) - f) / a).round().clamp(0.0, 255.0) as u8 } else { 0 }
        };
        p.0 = [limpio(0), limpio(1), limpio(2), (a * 255.0).round() as u8];
    }
    i
}

fn recortar(mut i: RgbaImage, mascara: &GrayImage) -> RgbaImage {
    let m = image::imageops::resize(mascara, i.width(), i.height(), FilterType::CatmullRom);
    for (p, m) in i.pixels_mut().zip(m.pixels()) {
        p.0[3] = p.0[3].min(m.0[0]);
        if p.0[3] == 0 {
            // Que el fondo no siga dentro del archivo.
            p.0 = [0; 4];
        }
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn cuadro(dentro: impl Fn(u32, u32) -> [u8; 3]) -> RgbaImage {
        RgbaImage::from_fn(100, 80, |x, y| {
            let [r, g, b] = if (30..70).contains(&x) && (20..60).contains(&y) { dentro(x, y) } else { [250, 250, 250] };
            Rgba([r, g, b, 255])
        })
    }

    #[test]
    fn un_logo_se_recorta_por_color() {
        let i = cuadro(|x, y| if x == 50 && y == 40 { [250; 3] } else { [200, 0, 0] });
        let f = fondo_de_dibujo(&i).unwrap();
        assert_eq!(f, [250; 3]);
        let s = por_color(i, f);
        assert_eq!(s.get_pixel(3, 3).0[3], 0);
        assert_eq!(s.get_pixel(50, 40).0[3], 0, "los huecos también");
        assert_eq!(s.get_pixel(40, 40).0, [200, 0, 0, 255]);
    }

    #[test]
    fn un_borde_suave_no_deja_halo() {
        // Un 25 % de negro sobre blanco.
        let s = por_color(RgbaImage::from_pixel(1, 1, Rgba([228, 228, 228, 255])), [255; 3]);
        let [r, _, _, a] = s.get_pixel(0, 0).0;
        assert!((100..160).contains(&a) && r < 215, "{r} {a}");
    }

    #[test]
    fn lo_quitado_no_sigue_escondido() {
        let i = RgbaImage::from_pixel(2, 1, Rgba([9, 8, 7, 255]));
        let s = recortar(i, &GrayImage::from_raw(2, 1, vec![0, 255]).unwrap());
        assert_eq!((s.get_pixel(0, 0).0, s.get_pixel(1, 0).0), ([0; 4], [9, 8, 7, 255]));
    }

    #[test]
    fn una_foto_no_se_recorta_por_color() {
        let ruido = |x: u32, y: u32| [(x * 37 + y * 91) as u8, (x * 53 + y * 17) as u8, 90];
        assert_eq!(fondo_de_dibujo(&cuadro(ruido)), None, "un producto sobre blanco");
        let i = RgbaImage::from_fn(100, 80, |x, y| Rgba([(x * 2) as u8, (y * 3) as u8, 0, 255]));
        assert_eq!(fondo_de_dibujo(&i), None, "sin fondo liso");
        assert_eq!(fondo_de_dibujo(&cuadro(|_, _| [250; 3])), None, "no hay nada dentro");
    }
}
