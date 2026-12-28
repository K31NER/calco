//! Leer, escribir y escuchar el portapapeles de Windows.

use std::{
    io::Cursor,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    ptr::{copy_nonoverlapping, null, null_mut},
    sync::mpsc,
    thread::{self, JoinHandle},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use calco_nucleo::{Elemento, Historial, MAX_IMAGEN, MAX_TEXTO, Nuevo, Tipo};
use image::{DynamicImage, ImageFormat, RgbaImage, codecs::bmp::BmpDecoder};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{BI_BITFIELDS, BITMAPV5HEADER},
        System::{
            DataExchange::*,
            LibraryLoader::GetModuleHandleW,
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
            Threading::GetCurrentThreadId,
        },
        UI::{
            Shell::{DROPFILES, DragQueryFileW},
            WindowsAndMessaging::*,
        },
    },
    w,
};

const TEXTO: u32 = CF_UNICODETEXT as u32;
const ARCHIVOS: u32 = CF_HDROP as u32;
const DIB: u32 = CF_DIB as u32;
const DIBV5: u32 = CF_DIBV5 as u32;

/// Otro programa puede tenerlo abierto justo al copiar. La ventana insiste durante 0,3 s;
/// quien escucha no hace esperar a nadie, y sigue hasta 3 s.
const INTENTOS: u32 = 10;
const INTENTOS_ESCUCHA: u32 = 100;
const PAUSA: Duration = Duration::from_millis(30);

/// Lo que se espera antes de leer. Muchos programas copian en varios pasos, y encontrarse
/// el portapapeles ocupado a mitad les haría fallar.
const CALMA: Duration = Duration::from_millis(80);

fn formato(nombre: windows_sys::core::PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(nombre) }
}

fn hay(formato: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(formato) != 0 }
}

/// La marca de lo que pone Calco, para no registrarlo otra vez.
fn marca_propia() -> u32 {
    formato(w!("Calco"))
}

/// Lo máximo que se lee de cada formato. En UTF-16 cada letra ocupa el doble, y una imagen
/// sin comprimir, mucho más que su PNG.
const TOPE_TEXTO: usize = 2 * MAX_TEXTO + 2;
const TOPE_DIB: usize = 512 * 1024 * 1024;

/// Portapapeles abierto; se cierra al soltarlo.
struct Abierto;

impl Abierto {
    fn abrir(duena: HWND, intentos: u32) -> Result<Abierto> {
        for i in 0..intentos {
            if i > 0 {
                thread::sleep(PAUSA);
            }
            if unsafe { OpenClipboard(duena) } != 0 {
                return Ok(Abierto);
            }
        }
        bail!("otro programa tiene ocupado el portapapeles")
    }

    /// Lo que ocupa un formato, sin copiarlo; 0 si no está.
    fn tamano(&self, formato: u32) -> usize {
        if !hay(formato) {
            return 0;
        }
        unsafe {
            let h = GetClipboardData(formato);
            if h.is_null() { 0 } else { GlobalSize(h) }
        }
    }

    /// Copia los bytes de un formato. `None` si no está, no se puede leer o pasa del tope.
    fn datos(&self, formato: u32, tope: usize) -> Option<Vec<u8>> {
        if !hay(formato) {
            return None;
        }
        unsafe {
            let h = GetClipboardData(formato);
            if h.is_null() {
                return None;
            }
            if GlobalSize(h) > tope {
                return None;
            }
            let p = GlobalLock(h);
            if p.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(p.cast::<u8>(), GlobalSize(h)).to_vec();
            GlobalUnlock(h);
            Some(v)
        }
    }

    fn poner(&self, formato: u32, datos: &[u8]) -> Result<()> {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, datos.len().max(1));
            ensure!(!h.is_null(), "sin memoria para copiar");
            let p = GlobalLock(h);
            if p.is_null() {
                GlobalFree(h);
                bail!("sin memoria para copiar");
            }
            copy_nonoverlapping(datos.as_ptr(), p.cast(), datos.len());
            GlobalUnlock(h);
            // Si sale bien, la memoria pasa a ser de Windows.
            if SetClipboardData(formato, h).is_null() {
                GlobalFree(h);
                bail!("Windows no aceptó lo copiado (error {})", GetLastError());
            }
        }
        Ok(())
    }
}

impl Drop for Abierto {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

/// Lo que hay ahora. `None` si está vacío, es privado o no es de un tipo admitido.
pub fn leer() -> Result<Option<Nuevo>> {
    leer_con(INTENTOS)
}

fn leer_con(intentos: u32) -> Result<Option<Nuevo>> {
    let a = Abierto::abrir(null_mut(), intentos)?;
    if privado(&a) {
        return Ok(None);
    }
    if hay(ARCHIVOS) {
        return Ok(archivos().map(Nuevo::Archivos));
    }
    let texto = a.datos(TEXTO, TOPE_TEXTO).map(|b| de_utf16(&b)).filter(|t| !t.trim().is_empty());
    if texto.is_none() && a.tamano(TEXTO) > TOPE_TEXTO {
        return Ok(None);
    }
    let html = a.datos(formato(w!("HTML Format")), MAX_TEXTO).and_then(|b| fragmento(&b));
    // Excel o Word ponen además una imagen de lo copiado: si hay texto, manda el texto.
    let Some(texto) = texto else {
        let png = a.datos(formato(w!("PNG")), MAX_IMAGEN);
        let dib = if png.is_some() { None } else { a.datos(DIBV5, TOPE_DIB).or_else(|| a.datos(DIB, TOPE_DIB)) };
        // Convertir puede tardar: antes se deja libre el portapapeles.
        drop(a);
        return match (png, dib) {
            (Some(png), _) => de_png(png).map(Some),
            (_, Some(dib)) => de_dib(&dib).map(Some),
            _ => Ok(html.and_then(|h| imagen_del_html(&h)).map(Nuevo::Texto)),
        };
    };
    Ok(Some(match html {
        Some(html) => Nuevo::Html { html, texto },
        None => Nuevo::Texto(texto),
    }))
}

/// Los gestores de contraseñas marcan lo suyo para que no quede en ningún historial.
fn privado(a: &Abierto) -> bool {
    hay(formato(w!("ExcludeClipboardContentFromMonitorProcessing")))
        || hay(formato(w!("Clipboard Viewer Ignore")))
        || a.datos(formato(w!("CanIncludeInClipboardHistory")), 64).is_some_and(|b| b.starts_with(&[0; 4]))
}

/// Con el portapapeles ya abierto.
fn archivos() -> Option<Vec<PathBuf>> {
    unsafe {
        let h = GetClipboardData(ARCHIVOS);
        if h.is_null() {
            return None;
        }
        let n = DragQueryFileW(h, u32::MAX, null_mut(), 0);
        let rutas = (0..n).map(|i| {
            let mut b = vec![0u16; DragQueryFileW(h, i, null_mut(), 0) as usize + 1];
            let n = DragQueryFileW(h, i, b.as_mut_ptr(), b.len() as u32) as usize;
            PathBuf::from(std::ffi::OsString::from_wide(&b[..n]))
        });
        Some(rutas.collect::<Vec<_>>()).filter(|r| !r.is_empty())
    }
}

fn de_utf16(b: &[u8]) -> String {
    let u: Vec<u16> = b.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&u)
}

/// Lo copiado dentro de «HTML Format», que empieza con una cabecera de posiciones.
fn fragmento(b: &[u8]) -> Option<String> {
    let cabecera = String::from_utf8_lossy(&b[..b.len().min(1024)]);
    let posicion = |clave: &str| -> Option<usize> {
        cabecera.lines().find_map(|l| l.strip_prefix(clave)).and_then(|v| v.trim().parse().ok())
    };
    let trozo = b.get(posicion("StartFragment:")?..posicion("EndFragment:")?)?;
    Some(String::from_utf8_lossy(trozo).trim().to_string()).filter(|t| !t.is_empty())
}

/// La dirección de la primera imagen, si está en la web.
fn imagen_del_html(html: &str) -> Option<String> {
    // En ASCII, las posiciones no cambian al pasar a minúsculas.
    let desde = html.to_ascii_lowercase().find("<img")?;
    let resto = &html[desde..];
    let i = resto.to_ascii_lowercase().find(" src=")? + 5;
    let comilla = resto[i..].chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let url = resto[i + 1..].split(comilla).next()?.replace("&amp;", "&");
    (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
}

/// «HTML Format» con sus posiciones, en bytes.
fn con_cabecera(html: &str) -> String {
    const ANTES: &str = "<html><body>\r\n<!--StartFragment-->";
    const DESPUES: &str = "<!--EndFragment-->\r\n</body></html>";
    let cabecera = |a: usize, b: usize, c: usize, d: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n"
        )
    };
    let a = cabecera(0, 0, 0, 0).len();
    let c = a + ANTES.len();
    let d = c + html.len();
    format!("{}{ANTES}{html}{DESPUES}", cabecera(a, d + DESPUES.len(), c, d))
}

fn de_png(mut png: Vec<u8>) -> Result<Nuevo> {
    // La memoria de Windows puede traer bytes de sobra tras el final del PNG.
    if let Some(i) = png.windows(8).rposition(|v| v == b"IEND\xAE\x42\x60\x82") {
        png.truncate(i + 8);
    }
    let lector = image::ImageReader::with_format(Cursor::new(&png), ImageFormat::Png);
    let (ancho, alto) = lector.into_dimensions().context("imagen ilegible")?;
    Ok(Nuevo::Imagen { png, ancho, alto })
}

fn de_dib(dib: &[u8]) -> Result<Nuevo> {
    let lector = BmpDecoder::new_without_file_header(Cursor::new(dib)).context("imagen ilegible")?;
    let mut i = DynamicImage::from_decoder(lector).context("imagen ilegible")?.into_rgba8();
    // Muchos programas dejan la transparencia a cero sin querer decir «invisible».
    if i.pixels().all(|p| p.0[3] == 0) {
        i.pixels_mut().for_each(|p| p.0[3] = 255);
    }
    let (ancho, alto) = i.dimensions();
    let mut png = Vec::new();
    i.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    Ok(Nuevo::Imagen { png, ancho, alto })
}

fn a_dibv5(i: &RgbaImage) -> Vec<u8> {
    const SRGB: u32 = 0x7352_4742;
    let (ancho, alto) = i.dimensions();
    let mut c: BITMAPV5HEADER = unsafe { std::mem::zeroed() };
    c.bV5Size = size_of::<BITMAPV5HEADER>() as u32;
    c.bV5Width = ancho as i32;
    c.bV5Height = alto as i32;
    c.bV5Planes = 1;
    c.bV5BitCount = 32;
    c.bV5Compression = BI_BITFIELDS;
    c.bV5SizeImage = ancho * alto * 4;
    (c.bV5RedMask, c.bV5GreenMask, c.bV5BlueMask, c.bV5AlphaMask) =
        (0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000);
    c.bV5CSType = SRGB;
    let mut v = bytes_de(&c).to_vec();
    v.reserve(c.bV5SizeImage as usize);
    // De abajo arriba, en azul, verde, rojo y transparencia.
    for fila in i.rows().rev() {
        v.extend(fila.flat_map(|p| [p.0[2], p.0[1], p.0[0], p.0[3]]));
    }
    v
}

fn a_hdrop(rutas: &[PathBuf]) -> Vec<u8> {
    let mut c: DROPFILES = unsafe { std::mem::zeroed() };
    c.pFiles = size_of::<DROPFILES>() as u32;
    c.fWide = 1;
    let mut v = bytes_de(&c).to_vec();
    for r in rutas {
        v.extend(r.as_os_str().encode_wide().chain([0]).flat_map(u16::to_le_bytes));
    }
    v.extend([0, 0]);
    v
}

/// Solo para estructuras de Windows sin huecos ni punteros.
fn bytes_de<T: Copy>(t: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts((&raw const *t).cast(), size_of::<T>()) }
}

/// Pone un elemento en el portapapeles, con la marca de Calco.
pub fn escribir(e: &Elemento) -> Result<()> {
    // Todo se prepara antes de abrir: si algo falla, lo que hubiera sigue ahí.
    let mut formatos: Vec<(u32, Vec<u8>)> = Vec::new();
    if let Some(ruta) = &e.imagen {
        let png = std::fs::read(ruta).context("la imagen ya no está")?;
        let i = image::load_from_memory(&png).context("imagen ilegible")?.into_rgba8();
        formatos.push((DIBV5, a_dibv5(&i)));
        formatos.push((formato(w!("PNG")), png));
    } else if !e.rutas.is_empty() {
        formatos.push((ARCHIVOS, a_hdrop(&e.rutas)));
    } else {
        formatos.push((TEXTO, e.texto.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()));
        if let Some(h) = &e.html {
            formatos.push((formato(w!("HTML Format")), con_cabecera(h).into_bytes()));
        }
    }
    let ventana = Ventana::nueva()?;
    let a = Abierto::abrir(ventana.0, INTENTOS)?;
    ensure!(unsafe { EmptyClipboard() } != 0, "no se pudo vaciar el portapapeles");
    a.poner(marca_propia(), &[1])?;
    for (f, datos) in &formatos {
        a.poner(*f, datos)?;
    }
    Ok(())
}

/// Copia un texto que hizo Calco y lo deja el primero de la lista. Quien escucha no lo registra
/// otra vez, porque lleva la marca. Si no hay texto, no toca nada.
pub fn copiar(texto: &str, h: &mut Historial, ahora: i64) -> Result<()> {
    if texto.trim().is_empty() {
        return Ok(());
    }
    // Primero a la lista: si el portapapeles está ocupado, el texto no se pierde.
    h.agregar(Nuevo::Texto(texto.into()), ahora)?;
    let e = Elemento {
        id: 0,
        tipo: Tipo::Texto,
        texto: texto.into(),
        html: None,
        imagen: None,
        miniatura: None,
        medidas: None,
        rutas: Vec::new(),
        fijado: false,
        copiado: ahora,
    };
    escribir(&e).context("El texto está en tu lista, pero no se pudo copiar")
}

/// Ventana invisible que solo recibe mensajes. Se destruye al soltarla.
struct Ventana(HWND);

impl Ventana {
    fn nueva() -> Result<Ventana> {
        let h = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        ensure!(!h.is_null(), "no se pudo crear la ventana de mensajes (error {})", unsafe { GetLastError() });
        Ok(Ventana(h))
    }
}

impl Drop for Ventana {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

/// Vigila el portapapeles hasta que se suelta.
pub struct Escucha {
    hilo: Option<JoinHandle<()>>,
    id: u32,
}

/// Llama a `avisar`, desde otro hilo, con cada cosa que copie otro programa, o con el error
/// si no se pudo leer.
pub fn escuchar(avisar: impl Fn(Result<Nuevo>) + Send + 'static) -> Result<Escucha> {
    let (listo, espera) = mpsc::channel();
    let hilo = thread::Builder::new().name("portapapeles".into()).spawn(move || {
        let ventana = match Ventana::nueva() {
            Ok(v) if unsafe { AddClipboardFormatListener(v.0) } != 0 => v,
            Ok(_) => return drop(listo.send(Err(anyhow::anyhow!("Windows no deja escuchar el portapapeles")))),
            Err(e) => return drop(listo.send(Err(e))),
        };
        let _ = listo.send(Ok(unsafe { GetCurrentThreadId() }));
        let mut m: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut m, null_mut(), 0, 0) } > 0 {
            if m.message != WM_CLIPBOARDUPDATE {
                unsafe { DispatchMessageW(&m) };
                continue;
            }
            // Cada aviso nuevo vuelve a empezar la espera; al final se lee una sola vez.
            loop {
                thread::sleep(CALMA);
                let mut otro = false;
                while unsafe { PeekMessageW(&mut m, null_mut(), WM_CLIPBOARDUPDATE, WM_CLIPBOARDUPDATE, PM_REMOVE) }
                    != 0
                {
                    otro = true;
                }
                if !otro {
                    break;
                }
            }
            if !hay(marca_propia()) {
                match leer_con(INTENTOS_ESCUCHA) {
                    Ok(Some(n)) => avisar(Ok(n)),
                    Ok(None) => {}
                    Err(e) => avisar(Err(e)),
                }
            }
        }
        unsafe { RemoveClipboardFormatListener(ventana.0) };
    })?;
    let id = espera.recv().context("el hilo del portapapeles no arrancó")??;
    Ok(Escucha { hilo: Some(hilo), id })
}

impl Drop for Escucha {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.id, WM_QUIT, 0, 0) };
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}
