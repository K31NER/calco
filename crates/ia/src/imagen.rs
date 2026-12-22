//! El texto de una captura, en orden de lectura.

use anyhow::{Context, Result, ensure};
use ocria::{OcrResult, OcriaEngine};

pub fn leer(m: &OcriaEngine, png: &[u8]) -> Result<String> {
    let i = image::load_from_memory_with_format(png, image::ImageFormat::Png).context("no se pudo leer la imagen")?;
    // Lo transparente se lee sobre blanco, que es como se suele ver.
    let mut i = i.into_rgba8();
    for p in i.pixels_mut() {
        let a = u16::from(p.0[3]);
        for c in &mut p.0[..3] {
            *c = ((u16::from(*c) * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    let rgb = image::DynamicImage::ImageRgba8(i).into_rgb8();
    let (w, h) = rgb.dimensions();
    let texto = ordenar(m.run_with(&rgb, w, h, true, false)?);
    ensure!(!texto.is_empty(), "No se encontró texto en la imagen");
    Ok(texto)
}

/// Junta en un renglón lo que está a la misma altura, y deja un renglón en blanco entre párrafos.
fn ordenar(mut r: Vec<OcrResult>) -> String {
    r.retain(|l| !l.text.trim().is_empty());
    let centro = |l: &OcrResult| (l.bbox[1] + l.bbox[3]) / 2.0;
    let alto = |l: &OcrResult| (l.bbox[3] - l.bbox[1]).max(1.0);
    r.sort_by(|a, b| centro(a).total_cmp(&centro(b)));
    let mut renglones: Vec<Vec<OcrResult>> = Vec::new();
    for l in r {
        match renglones.last_mut() {
            Some(v) if (centro(&l) - centro(&v[0])).abs() < alto(&l).min(alto(&v[0])) * 0.5 => v.push(l),
            _ => renglones.push(vec![l]),
        }
    }
    let mut t = String::new();
    let mut antes: Option<(f32, f32)> = None;
    for mut v in renglones {
        v.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));
        let arriba = v.iter().map(|l| l.bbox[1]).fold(f32::MAX, f32::min);
        let abajo = v.iter().map(|l| l.bbox[3]).fold(0.0, f32::max);
        if let Some((fin, h)) = antes {
            t.push_str(if arriba - fin > h.min(abajo - arriba) * 1.1 { "\n\n" } else { "\n" });
        }
        t.push_str(&v.iter().map(|l| l.text.trim()).collect::<Vec<_>>().join(" "));
        antes = Some((abajo, abajo - arriba));
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(text: &str, x: f32, y: f32) -> OcrResult {
        let bbox = [x, y, x + 50.0, y + 20.0];
        OcrResult {
            text: text.into(),
            bbox,
            confidence: 1.0,
            polygon: None,
            words: vec![],
            rotation: None,
            faint: false,
        }
    }

    #[test]
    fn ordena_como_se_lee() {
        let r =
            vec![l("tres", 0.0, 90.0), l("dos", 100.0, 3.0), l("uno", 0.0, 0.0), l("y", 0.0, 25.0), l(" ", 0.0, 50.0)];
        assert_eq!(ordenar(r), "uno dos\ny\n\ntres");
        assert_eq!(ordenar(vec![]), "");
    }
}
