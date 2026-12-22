//! Devolver el foco a donde estaba el usuario y pegar ahí.

use std::{
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

/// La ventana que estaba al frente antes de abrir Calco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Destino(HWND);

impl Default for Destino {
    fn default() -> Self {
        Destino(null_mut())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    Pegado,
    /// Windows no deja enviar teclas a esa ventana, o ya no está.
    SoloCopiado,
}

pub fn frente() -> Destino {
    Destino(unsafe { GetForegroundWindow() })
}

/// Pasa el foco a `d` y envía Ctrl + V. Hay que llamarla con Calco todavía al frente:
/// Windows solo deja ceder el foco a quien lo tiene.
pub fn pegar_en(d: Destino) -> Resultado {
    if d.0.is_null() || unsafe { IsWindow(d.0) } == 0 || es_de_administrador(d.0) || !poner_delante(d.0) {
        return Resultado::SoloCopiado;
    }
    let mut teclas = Vec::new();
    // Si el usuario aún tiene pulsada otra tecla, Ctrl + V sería otra cosa.
    for t in [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN] {
        if unsafe { GetAsyncKeyState(t as i32) } < 0 {
            teclas.push(tecla(t, false));
        }
    }
    teclas.extend([tecla(VK_CONTROL, true), tecla(VK_V, true), tecla(VK_V, false), tecla(VK_CONTROL, false)]);
    let n = unsafe { SendInput(teclas.len() as u32, teclas.as_ptr(), size_of::<INPUT>() as i32) };
    if n as usize == teclas.len() { Resultado::Pegado } else { Resultado::SoloCopiado }
}

/// Trae una ventana al frente y espera a que lo esté.
pub(crate) fn poner_delante(h: HWND) -> bool {
    let limite = Instant::now() + Duration::from_millis(300);
    unsafe { SetForegroundWindow(h) };
    while unsafe { GetForegroundWindow() } != h {
        if Instant::now() > limite {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
    true
}

/// Windows solo deja venir al frente a quien recibió la última tecla. Enviar una sin
/// función desde aquí lo cumple.
pub fn ganar_permiso() {
    const SIN_FUNCION: VIRTUAL_KEY = 0xE8;
    let teclas = [tecla(SIN_FUNCION, true), tecla(SIN_FUNCION, false)];
    unsafe { SendInput(2, teclas.as_ptr(), size_of::<INPUT>() as i32) };
}

fn tecla(t: VIRTUAL_KEY, baja: bool) -> INPUT {
    #[allow(non_snake_case)]
    let dwFlags = if baja { 0 } else { KEYEVENTF_KEYUP };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: t, wScan: 0, dwFlags, time: 0, dwExtraInfo: 0 } },
    }
}

fn es_de_administrador(h: HWND) -> bool {
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(h, &mut id);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if p.is_null() {
            return false;
        }
        // Si ni siquiera se puede preguntar, tiene más permisos que Calco.
        let suyo = elevado(p).unwrap_or(true);
        CloseHandle(p);
        suyo && !elevado(GetCurrentProcess()).unwrap_or(false)
    }
}

unsafe fn elevado(proceso: HANDLE) -> Option<bool> {
    let mut ficha = null_mut();
    if unsafe { OpenProcessToken(proceso, TOKEN_QUERY, &mut ficha) } == 0 {
        return None;
    }
    let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut n = 0;
    let bien = unsafe {
        let b = GetTokenInformation(
            ficha,
            TokenElevation,
            (&raw mut e).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut n,
        );
        CloseHandle(ficha);
        b
    };
    (bien != 0).then_some(e.TokenIsElevated != 0)
}
