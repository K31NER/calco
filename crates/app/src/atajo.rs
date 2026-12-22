//! El atajo que abre Calco: Win + V con un gancho de teclado, o Ctrl + Alt + V.

use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::mpsc,
    thread::{self, JoinHandle},
};

use anyhow::{Context, Result, anyhow};
use calco_nucleo::Atajo;
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Accion {
    /// La tecla sigue su camino.
    Dejar,
    /// Es parte del atajo: los demás programas no la ven.
    Tragar,
    /// Como `Tragar`, y además abre Calco.
    Disparar,
}

/// Reconoce Win + V a partir de las teclas que bajan y suben. No guarda nada más.
#[derive(Default)]
pub(crate) struct Combo {
    win: bool,
    /// Bits de Mayús, Ctrl y Alt, izquierda y derecha.
    otros: u8,
    /// La V que está bajada ya se tragó.
    tragada: bool,
    /// Cuándo bajó la V por última vez, en milisegundos de Windows.
    ultima: u32,
}

impl Combo {
    pub(crate) fn tecla(&mut self, vk: u32, baja: bool) -> Accion {
        const OTROS: [VIRTUAL_KEY; 6] = [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU];
        let vk = vk as VIRTUAL_KEY;
        if vk == VK_LWIN || vk == VK_RWIN {
            self.win = baja;
        } else if let Some(i) = OTROS.iter().position(|o| *o == vk) {
            self.otros = if baja { self.otros | 1 << i } else { self.otros & !(1 << i) };
        } else if vk == VK_V {
            if self.tragada {
                self.tragada = baja;
                return Accion::Tragar;
            }
            if baja && self.win && self.otros == 0 {
                self.tragada = true;
                return Accion::Disparar;
            }
        }
        Accion::Dejar
    }

    /// Antes de cada V que baja. Windows no avisa de todas las teclas (por ejemplo, al
    /// bloquear el equipo).
    pub(crate) fn corregir(&mut self, win: bool, otros: bool, ms: u32) {
        // Mantenida, la V se repite al menos cada segundo. Tras más tiempo es otra pulsación,
        // y la anterior se soltó sin que llegara el aviso.
        const REPETICION: u32 = 1200;
        if ms.wrapping_sub(self.ultima) > REPETICION {
            self.tragada = false;
        }
        self.ultima = ms;
        self.win = win;
        if !otros {
            self.otros = 0;
        }
    }
}

/// Mantiene el atajo activo hasta que se suelta.
pub struct Vigia {
    hilo: Option<JoinHandle<()>>,
    id: u32,
}

/// Llama a `pulsado`, desde otro hilo, con cada pulsación. `pulsado` debe volver enseguida:
/// Windows desactiva los ganchos de teclado que tardan.
pub fn vigilar(a: Atajo, pulsado: impl Fn() + Send + 'static) -> Result<Vigia> {
    let (listo, espera) = mpsc::channel();
    let hilo = thread::Builder::new().name("atajo".into()).spawn(move || {
        let registro = match a {
            Atajo::WinV => Registro::gancho(Box::new(pulsado)),
            Atajo::CtrlAltV => Registro::tecla(Box::new(pulsado)),
        };
        let bien = registro.is_ok();
        let _ = listo.send(registro.as_ref().map(|_| unsafe { GetCurrentThreadId() }).map_err(|e| anyhow!("{e:#}")));
        if !bien {
            return;
        }
        let mut m: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut m, null_mut(), 0, 0) } > 0 {
            if m.message == WM_HOTKEY {
                avisar();
            }
        }
    })?;
    let id = espera.recv().context("el hilo del atajo no arrancó")??;
    Ok(Vigia { hilo: Some(hilo), id })
}

impl Drop for Vigia {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.id, WM_QUIT, 0, 0) };
        if let Some(h) = self.hilo.take() {
            let _ = h.join();
        }
    }
}

type Aviso = Box<dyn Fn()>;

thread_local! {
    // Windows llama al gancho en el mismo hilo que lo puso.
    static COMBO: RefCell<Combo> = RefCell::default();
    static AVISO: RefCell<Option<Aviso>> = const { RefCell::new(None) };
}

fn avisar() {
    AVISO.with_borrow(|a| a.iter().for_each(|a| a()));
}

/// Lo registrado en Windows; se quita al soltarlo, en el mismo hilo.
enum Registro {
    Gancho(HHOOK),
    Tecla,
}

impl Registro {
    fn gancho(aviso: Aviso) -> Result<Registro> {
        AVISO.set(Some(aviso));
        let h = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), GetModuleHandleW(null()), 0) };
        if h.is_null() {
            return Err(anyhow!("Windows no deja usar Win + V (error {})", unsafe { GetLastError() }));
        }
        Ok(Registro::Gancho(h))
    }

    fn tecla(aviso: Aviso) -> Result<Registro> {
        AVISO.set(Some(aviso));
        let modificadores = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        if unsafe { RegisterHotKey(null_mut(), 1, modificadores, VK_V as u32) } == 0 {
            return Err(anyhow!("otro programa ya usa Ctrl + Alt + V"));
        }
        Ok(Registro::Tecla)
    }
}

impl Drop for Registro {
    fn drop(&mut self) {
        unsafe {
            match self {
                Registro::Gancho(h) => UnhookWindowsHookEx(*h),
                Registro::Tecla => UnregisterHotKey(null_mut(), 1),
            }
        };
    }
}

unsafe extern "system" fn gancho(codigo: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if codigo == HC_ACTION as i32 {
        // Con HC_ACTION, Windows garantiza que `l` apunta a esta estructura.
        let k = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        let baja = matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let accion = COMBO.with_borrow_mut(|c| {
            if k.vkCode == VK_V as u32 && baja {
                let bajada = |t: VIRTUAL_KEY| unsafe { GetAsyncKeyState(t as i32) < 0 };
                c.corregir(
                    bajada(VK_LWIN) || bajada(VK_RWIN),
                    [VK_SHIFT, VK_CONTROL, VK_MENU].into_iter().any(bajada),
                    k.time,
                );
            }
            c.tecla(k.vkCode, baja)
        });
        if accion == Accion::Disparar {
            tapar_win();
            avisar();
        }
        if accion != Accion::Dejar {
            return 1;
        }
    }
    unsafe { CallNextHookEx(null_mut(), codigo, w, l) }
}

/// Envía una tecla sin función: así, al soltar Win no se abre el menú Inicio.
fn tapar_win() {
    const SIN_FUNCION: VIRTUAL_KEY = 0xE8;
    let tecla = |subir| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: SIN_FUNCION, wScan: 0, dwFlags: subir, time: 0, dwExtraInfo: 0 } },
    };
    let teclas = [tecla(0), tecla(KEYEVENTF_KEYUP)];
    unsafe { SendInput(teclas.len() as u32, teclas.as_ptr(), size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: u32 = VK_V as u32;
    const WIN: u32 = VK_LWIN as u32;

    #[test]
    fn win_v_dispara_una_vez_y_se_traga_la_v() {
        let mut c = Combo::default();
        assert_eq!(c.tecla(WIN, true), Accion::Dejar);
        assert_eq!(c.tecla(V, true), Accion::Disparar);
        assert_eq!(c.tecla(V, true), Accion::Tragar, "repetición al mantenerla");
        assert_eq!(c.tecla(V, false), Accion::Tragar);
        assert_eq!(c.tecla(V, true), Accion::Disparar, "otra vez sin soltar Win");
        assert_eq!(c.tecla(V, false), Accion::Tragar);
        assert_eq!(c.tecla(WIN, false), Accion::Dejar);
        assert_eq!(c.tecla(V, true), Accion::Dejar);
        assert_eq!(c.tecla(V, false), Accion::Dejar);
    }

    #[test]
    fn soltar_win_antes_que_la_v() {
        let mut c = Combo::default();
        c.tecla(VK_RWIN as u32, true);
        assert_eq!(c.tecla(V, true), Accion::Disparar);
        c.tecla(VK_RWIN as u32, false);
        assert_eq!(c.tecla(V, true), Accion::Tragar, "la V sigue siendo la misma pulsación");
        assert_eq!(c.tecla(V, false), Accion::Tragar);
        assert_eq!(c.tecla(V, true), Accion::Dejar);
    }

    #[test]
    fn no_rompe_otros_atajos() {
        for m in [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU] {
            let mut c = Combo::default();
            c.tecla(m as u32, true);
            c.tecla(WIN, true);
            assert_eq!(c.tecla(V, true), Accion::Dejar);
            assert_eq!(c.tecla(V, false), Accion::Dejar);
            c.tecla(m as u32, false);
            assert_eq!(c.tecla(V, true), Accion::Disparar);
        }
        let mut c = Combo::default();
        c.tecla(WIN, true);
        assert_eq!(c.tecla(0x43, true), Accion::Dejar);
    }

    /// Con Win + L no llega el aviso de que se soltó Win: escribir una v no debe abrir Calco.
    #[test]
    fn se_corrige_si_se_perdio_una_tecla() {
        let mut c = Combo::default();
        c.tecla(WIN, true);
        c.corregir(false, false, 0);
        assert_eq!(c.tecla(V, true), Accion::Dejar);
        c.tecla(VK_LCONTROL as u32, true);
        c.corregir(true, false, 0);
        assert_eq!(c.tecla(V, true), Accion::Disparar);
    }

    /// Si se soltó la V donde el gancho no llega (pantalla de bloqueo), la siguiente es otra.
    #[test]
    fn una_v_soltada_a_escondidas_no_se_come_la_siguiente() {
        let mut c = Combo::default();
        c.tecla(WIN, true);
        c.corregir(true, false, 1000);
        assert_eq!(c.tecla(V, true), Accion::Disparar);
        c.corregir(true, false, 1500);
        assert_eq!(c.tecla(V, true), Accion::Tragar, "repetición al mantenerla");
        c.corregir(false, false, 9000);
        assert_eq!(c.tecla(V, true), Accion::Dejar);
    }

    #[test]
    fn un_atajo_ocupado_lo_dice() {
        let primero = vigilar(Atajo::CtrlAltV, || {});
        let Err(e) = vigilar(Atajo::CtrlAltV, || {}) else { panic!("se registró dos veces") };
        assert!(e.to_string().contains("Ctrl + Alt + V"), "{e}");
        // Al soltarlo queda libre otra vez.
        if primero.is_ok() {
            drop(primero);
            assert!(vigilar(Atajo::CtrlAltV, || {}).is_ok());
        }
    }
}
