//! Los iconos para las carpetas: Lucide (ISC) y Simple Icons (CC0).

use std::{cell::RefCell, collections::HashMap};

use slint::Image;

macro_rules! tabla {
    ($($n:literal)*) => { &[$(($n, include_bytes!(concat!("../ui/iconos/carpetas/", $n, ".svg")))),*] };
}

/// El nombre es lo que se guarda en disco: no cambiarlo.
#[rustfmt::skip]
const TABLA: &[(&str, &[u8])] = tabla![
    "folder" "star" "heart" "terminal" "code" "database" "server" "cloud"
    "globe" "key" "lock" "package" "cpu" "bug" "flask-conical" "bot"
    "zap" "rocket" "lightbulb" "book" "briefcase" "graduation-cap" "file-text" "pencil"
    "list-checks" "hash" "languages" "mail" "message-square" "phone" "users" "house"
    "calendar" "map-pin" "shopping-cart" "credit-card" "receipt" "calculator" "chart-column" "shield"
    "wrench" "monitor" "smartphone" "wifi" "palette" "camera" "music" "video"
    "gamepad-2" "python" "rust" "go" "javascript" "typescript" "nodedotjs" "react"
    "nextdotjs" "vuedotjs" "html5" "css" "tailwindcss" "php" "dart" "flutter"
    "kotlin" "swift" "docker" "kubernetes" "git" "github" "gitlab" "terraform"
    "nginx" "linux" "ubuntu" "gnubash" "postgresql" "mysql" "sqlite" "mongodb"
    "redis" "fastapi" "django" "jupyter" "pandas" "pytorch"
];

pub fn nombres() -> impl Iterator<Item = &'static str> {
    TABLA.iter().map(|i| i.0)
}

/// El dibujo de un icono; si no existe, una carpeta.
pub fn dibujo(nombre: &str) -> Image {
    thread_local! {
        static HECHOS: RefCell<HashMap<&'static str, Image>> = RefCell::default();
    }
    let (n, svg) = TABLA.iter().find(|i| i.0 == nombre).unwrap_or(&TABLA[0]);
    HECHOS.with_borrow_mut(|h| h.entry(n).or_insert_with(|| Image::load_from_svg_data(svg).unwrap_or_default()).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_se_dibujan() {
        let mut vistos = std::collections::HashSet::new();
        for (n, svg) in TABLA {
            assert!(vistos.insert(n), "{n} está repetido");
            let i = Image::load_from_svg_data(svg).unwrap_or_else(|_| panic!("{n} no se puede dibujar"));
            assert!(i.size().width > 0, "{n}");
        }
        assert_eq!(dibujo("no-existe").size(), dibujo("folder").size());
    }
}
