//! Preguntas a Windows: dónde está el cursor, qué hora es, cuándo empezó la sesión.

use std::{
    ffi::OsString,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::AsRawHandle,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr::{null, null_mut},
    time::SystemTime,
};

use anyhow::{Result, ensure};
use calco_nucleo::{Tamano, captura::Momento};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, HANDLE, HWND, POINT, RECT},
    Graphics::Gdi::*,
    System::{
        Com::CoTaskMemFree, JobObjects::*, Registry::*, RemoteDesktop::*, SystemInformation::GetLocalTime,
        Threading::CREATE_NO_WINDOW,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::{RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices},
        Shell::{FOLDERID_Desktop, FOLDERID_Downloads, SHGetKnownFolderPath, ShellExecuteW},
        WindowsAndMessaging::{GetCursorPos, GetWindowRect, SW_SHOWNORMAL},
    },
};
use windows_sys::core::{GUID, PCWSTR, w};

use crate::ventana::lados;

/// Distancia de la ventana al cursor, en píxeles.
const SEPARACION: i32 = 8;

/// La parte de un monitor que no tapa la barra de tareas, en píxeles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub izq: i32,
    pub arr: i32,
    pub der: i32,
    pub aba: i32,
}

impl Area {
    pub fn ancho(self) -> i32 {
        self.der - self.izq
    }

    pub fn alto(self) -> i32 {
        self.aba - self.arr
    }
}

impl From<RECT> for Area {
    fn from(r: RECT) -> Area {
        Area { izq: r.left, arr: r.top, der: r.right, aba: r.bottom }
    }
}

pub struct Monitor {
    /// Lo que no tapa la barra de tareas.
    pub libre: Area,
    pub entero: Area,
    pub escala: f32,
}

/// Lo más cerca posible de donde está, sin salirse del área.
pub(crate) fn encajar((x, y): (i32, i32), (ancho, alto): (i32, i32), a: Area) -> (i32, i32) {
    (x.min(a.der - ancho).max(a.izq), y.min(a.aba - alto).max(a.arr))
}

/// Junto al cursor y entera dentro del área.
pub(crate) fn colocar(cursor: (i32, i32), medida: (i32, i32), a: Area) -> (i32, i32) {
    let eje = |cursor: i32, medida: i32, desde: i32, hasta: i32| {
        let despues = cursor + SEPARACION;
        let sitio = if despues + medida <= hasta { despues } else { cursor - SEPARACION - medida };
        sitio.max(desde)
    };
    encajar((eje(cursor.0, medida.0, a.izq, a.der), eje(cursor.1, medida.1, a.arr, a.aba)), medida, a)
}

pub(crate) fn en_pixeles(t: Tamano, escala: f32) -> (i32, i32) {
    let (ancho, alto) = lados(t);
    ((ancho * escala).round() as i32, (alto * escala).round() as i32)
}

/// Posición y medida de la ventana, en píxeles, en el monitor donde está el cursor.
pub fn sitio(t: Tamano) -> ((i32, i32), (i32, i32)) {
    let (x, y) = cursor();
    let m = monitor(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) });
    let medida = en_pixeles(t, m.escala);
    (colocar((x, y), medida, m.libre), medida)
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Posición y medida de una ventana, en píxeles.
pub(crate) fn rectangulo(h: HWND) -> ((i32, i32), (i32, i32)) {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) };
    ((r.left, r.top), (r.right - r.left, r.bottom - r.top))
}

/// El monitor donde está una ventana.
pub(crate) fn monitor_de(h: HWND) -> Monitor {
    monitor(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) })
}

pub(crate) fn monitor_del_cursor() -> Monitor {
    let (x, y) = cursor();
    monitor(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

/// Dónde dejar una ventana ya abierta que cambia de tamaño.
pub(crate) fn sitio_al_crecer(h: HWND, t: Tamano) -> ((i32, i32), (i32, i32)) {
    let m = monitor_de(h);
    let medida = en_pixeles(t, m.escala);
    (encajar(rectangulo(h).0, medida, m.libre), medida)
}

fn monitor(m: HMONITOR) -> Monitor {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut ppp, mut _y) = (96, 96);
    unsafe {
        GetMonitorInfoW(m, &mut info);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut ppp, &mut _y);
    }
    Monitor { libre: info.rcWork.into(), entero: info.rcMonitor.into(), escala: ppp as f32 / 96.0 }
}

/// winit se apunta a la entrada directa del teclado, y Windows no llama a los ganchos de un
/// programa que lo haga mientras está al frente: Win + V abriría el portapapeles de Windows
/// encima de Calco. Aquí no se usa, así que se quita. Con el bucle de eventos ya creado.
pub fn quitar_entrada_directa() {
    const GENERICO: u16 = 1;
    const RATON: u16 = 2;
    const TECLADO: u16 = 6;
    let quitar =
        |uso| RAWINPUTDEVICE { usUsagePage: GENERICO, usUsage: uso, dwFlags: RIDEV_REMOVE, hwndTarget: null_mut() };
    let d = [quitar(TECLADO), quitar(RATON)];
    unsafe { RegisterRawInputDevices(d.as_ptr(), 2, size_of::<RAWINPUTDEVICE>() as u32) };
}

/// Milisegundos desde 1970.
pub fn ahora() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Cuándo se inició la sesión de Windows; 0 si no se sabe. El tiempo desde el arranque no
/// sirve: con el inicio rápido, apagar no lo pone a cero.
pub fn sesion() -> i64 {
    unsafe {
        let (mut p, mut n) = (null_mut(), 0);
        let bien = WTSQuerySessionInformationW(null_mut(), WTS_CURRENT_SESSION, WTSSessionInfo, &mut p, &mut n);
        if bien == 0 || p.is_null() {
            return 0;
        }
        let s = if n as usize >= size_of::<WTSINFOW>() { (*p.cast::<WTSINFOW>()).LogonTime } else { 0 };
        WTSFreeMemory(p.cast());
        s
    }
}

/// Un proceso que acaba, con todos los que haya abierto él, cuando se suelta esto o se
/// cierra Calco.
pub struct Jaula(HANDLE);

// Es solo un número que Windows deja usar desde cualquier hilo.
unsafe impl Send for Jaula {}

impl Jaula {
    pub fn de(hijo: &Child) -> Result<Jaula> {
        unsafe {
            let j = Jaula(CreateJobObjectW(null(), null()));
            ensure!(!j.0.is_null(), "Windows no dejó vigilar el proceso");
            let mut limites: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limites.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let bytes = size_of_val(&limites) as u32;
            let puesto =
                SetInformationJobObject(j.0, JobObjectExtendedLimitInformation, (&raw const limites).cast(), bytes);
            ensure!(
                puesto != 0 && AssignProcessToJobObject(j.0, hijo.as_raw_handle()) != 0,
                "Windows no dejó vigilar el proceso"
            );
            Ok(j)
        }
    }
}

impl Drop for Jaula {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Un programa sin ventana de consola.
pub fn programa(ruta: &Path) -> Command {
    let mut c = Command::new(ruta);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// Con su programa de siempre; si no tiene ninguno, lo señala en el Explorador.
pub fn abrir_archivo(r: &Path) {
    let ruta: Vec<u16> = r.as_os_str().encode_wide().chain([0]).collect();
    let hecho = unsafe { ShellExecuteW(null_mut(), w!("open"), ruta.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // Por debajo de 32 son errores.
    if hecho as usize <= 32 {
        // El Explorador no entiende las comillas que pone Rust.
        let _ = programa("explorer.exe".as_ref()).raw_arg(format!("/select,\"{}\"", r.display())).spawn();
    }
}

const ARRANQUE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Donde el Administrador de tareas apunta lo que el usuario deshabilita.
const PERMITIDOS: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");

/// Que este Calco se abra, o no, al iniciar Windows. Solo para este usuario: no pide permisos.
/// `a_mano`: lo acaba de elegir, así que también vale más que lo dicho al Administrador de tareas.
pub fn arrancar_con_windows(si: bool, a_mano: bool) -> Result<()> {
    let nombre = w!("Calco");
    let yo = std::env::current_exe()?;
    poner_arranque(nombre, si.then_some(&yo))?;
    if si && a_mano {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PERMITIDOS, nombre) };
    }
    Ok(())
}

fn poner_arranque(nombre: PCWSTR, programa: Option<&Path>) -> Result<()> {
    let r = match programa {
        Some(p) => {
            let orden: Vec<u16> = format!("\"{}\"", p.display()).encode_utf16().chain([0]).collect();
            let bytes = size_of_val(&orden[..]) as u32;
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, ARRANQUE, nombre, REG_SZ, orden.as_ptr().cast(), bytes) }
        }
        None => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, ARRANQUE, nombre) } {
            ERROR_FILE_NOT_FOUND => 0,
            r => r,
        },
    };
    ensure!(r == 0, "Windows no dejó cambiar lo que se abre al iniciar (error {r})");
    Ok(())
}

/// La carpeta de descargas del usuario, aunque la haya movido.
pub fn descargas() -> Option<PathBuf> {
    conocida(&FOLDERID_Downloads)
}

pub fn escritorio() -> Option<PathBuf> {
    conocida(&FOLDERID_Desktop)
}

fn conocida(cual: &GUID) -> Option<PathBuf> {
    let mut p = null_mut();
    unsafe {
        let r = SHGetKnownFolderPath(cual, 0, null_mut(), &mut p);
        let largo = if r == 0 { (0..).take_while(|&i| *p.add(i) != 0).count() } else { 0 };
        let ruta = (r == 0).then(|| OsString::from_wide(std::slice::from_raw_parts(p, largo)).into());
        CoTaskMemFree(p.cast());
        ruta
    }
}

/// El color de acento de Windows, en `0xRRGGBB`.
pub fn acento_de_windows() -> Option<u32> {
    let (mut c, mut n) = (0u32, 4u32);
    let (clave, valor) = (w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"));
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, clave, valor, RRF_RT_REG_DWORD, null_mut(), (&raw mut c).cast(), &mut n)
    };
    (r == 0).then(|| de_abgr(c))
}

/// Windows lo guarda al revés, y con la transparencia delante.
fn de_abgr(c: u32) -> u32 {
    c.swap_bytes() >> 8
}

/// Fecha y hora de aquí, para el nombre de un archivo.
pub fn fecha() -> String {
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        format!("{}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
    }
}

/// Este instante, con la fecha y la hora de aquí.
pub fn momento() -> Momento {
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        Momento {
            fecha: (t.wYear, t.wMonth as u8, t.wDay as u8),
            hora: (t.wHour as u8, t.wMinute as u8),
            ms: ahora() as u64,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calco_nucleo::Tamano;

    fn arranque(nombre: PCWSTR) -> Option<String> {
        let (mut b, mut n) = ([0u16; 300], 600u32);
        let r = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, ARRANQUE, nombre, RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr().cast(), &mut n)
        };
        (r == 0).then(|| String::from_utf16_lossy(&b[..n as usize / 2 - 1]))
    }

    const AREA: Area = Area { izq: 0, arr: 0, der: 1920, aba: 1040 };
    const M: (i32, i32) = (364, 500);

    fn dentro((x, y): (i32, i32), a: Area) -> bool {
        x >= a.izq && y >= a.arr && x + M.0 <= a.der && y + M.1 <= a.aba
    }

    #[test]
    fn junto_al_cursor() {
        assert_eq!(colocar((900, 300), M, AREA), (908, 308));
    }

    #[test]
    fn en_las_esquinas_queda_entera() {
        for c in [(0, 0), (1919, 0), (0, 1039), (1919, 1079)] {
            assert!(dentro(colocar(c, M, AREA), AREA), "{c:?}");
        }
        // Si no cabe a la derecha, sale a la izquierda del cursor, sin taparlo.
        assert_eq!(colocar((1900, 300), M, AREA), (1900 - 8 - 364, 308));
    }

    #[test]
    fn con_un_monitor_a_la_izquierda() {
        let a = Area { izq: -2560, arr: -200, der: 0, aba: 1200 };
        for c in [(-2560, -200), (-1, 1199), (-1200, 500)] {
            assert!(dentro(colocar(c, M, a), a), "{c:?}");
        }
    }

    #[test]
    fn si_no_cabe_manda_la_esquina_de_arriba() {
        let a = Area { izq: 0, arr: 0, der: 300, aba: 400 };
        assert_eq!(colocar((100, 100), M, a), (0, 0));
    }

    #[test]
    fn al_crecer_no_se_sale() {
        assert_eq!(encajar((1600, 600), M, AREA), (1920 - 364, 1040 - 500));
        assert_eq!(encajar((100, 100), M, AREA), (100, 100));
    }

    #[test]
    fn la_escala_cambia_la_medida() {
        assert_eq!(en_pixeles(Tamano::M, 1.0), (364, 500));
        assert_eq!(en_pixeles(Tamano::M, 1.5), (546, 750));
    }

    /// Con otro nombre, para no tocar el arranque de verdad.
    #[test]
    fn se_apunta_y_se_quita_del_arranque() {
        let n = w!("Calco (prueba)");
        let r = Path::new(r"C:\Año ñ\calco.exe");
        poner_arranque(n, Some(r)).unwrap();
        poner_arranque(n, Some(r)).unwrap();
        assert_eq!(arranque(n).as_deref(), Some(r#""C:\Año ñ\calco.exe""#));
        poner_arranque(n, None).unwrap();
        poner_arranque(n, None).unwrap();
        assert_eq!(arranque(n), None);
    }

    #[test]
    fn el_acento_de_windows_viene_al_reves() {
        // El azul de siempre, #0078D4.
        assert_eq!((de_abgr(0xffd47800), de_abgr(0x00d47800)), (0x0078d4, 0x0078d4));
        assert!(acento_de_windows().is_none_or(|c| c <= 0xffffff));
    }

    #[test]
    fn windows_dice_cuando_empezo_la_sesion() {
        let s = sesion();
        assert!(s > 0);
        assert_eq!(s, sesion());
    }
}
