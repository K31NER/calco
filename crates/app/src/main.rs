#![windows_subsystem = "windows"]

use std::{path::PathBuf, process::ExitCode, ptr::null, thread};

use anyhow::{Context, Result};
use calco_app::{app::Lugares, sistema};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
        UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, MB_ICONERROR, MB_OK, MessageBoxW},
    },
    w,
};

/// `calco`, `calco --datos <carpeta>` o `calco --muestra …`
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let hecho = match args.first().map(String::as_str) {
        Some("--muestra") => calco_app::muestra::correr(&args[1..]),
        Some("--datos") => args.get(1).context("falta la carpeta").and_then(|c| {
            // Todo dentro, para probar sin tocar nada del usuario.
            let datos = PathBuf::from(c);
            correr(Lugares {
                modelos: datos.join("modelos"),
                convertidos: datos.join("convertidos"),
                datos,
                con_windows: false,
            })
        }),
        _ => lugares().and_then(correr),
    };
    let Err(e) = hecho else { return ExitCode::SUCCESS };
    if args.first().is_some_and(|a| a == "--muestra") {
        eprintln!("calco: {e:#}");
        return ExitCode::FAILURE;
    }
    let texto: Vec<u16> = format!("Calco no pudo arrancar.\n\n{e:#}").encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(std::ptr::null_mut(), texto.as_ptr(), w!("Calco"), MB_OK | MB_ICONERROR) };
    ExitCode::FAILURE
}

fn lugares() -> Result<Lugares> {
    let de = |v| std::env::var_os(v).map(PathBuf::from).context("Windows no dice dónde guardar los datos");
    let locales = de("LOCALAPPDATA")?.join("Calco");
    let descargas = sistema::descargas().map(|d| d.join("Calco"));
    Ok(Lugares {
        datos: de("APPDATA")?.join("Calco"),
        modelos: locales.join("modelos"),
        convertidos: descargas.unwrap_or_else(|| locales.join("convertidos")),
        con_windows: true,
    })
}

fn correr(lugares: Lugares) -> Result<()> {
    // Un solo Calco por sesión: si ya hay uno, se le pide que se abra.
    let aviso = unsafe { CreateEventW(null(), 0, 0, w!("Local\\Calco.abrir")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(aviso);
        }
        return Ok(());
    }
    let aviso = aviso as usize;
    thread::Builder::new().name("otra instancia".into()).spawn(move || {
        while unsafe { WaitForSingleObject(aviso as _, INFINITE) } == WAIT_OBJECT_0 {
            calco_app::app::en_la_ventana(|app| app.abrir());
        }
    })?;
    calco_app::app::correr(lugares)
}
