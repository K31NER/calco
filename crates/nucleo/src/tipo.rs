//! Qué clase de cosa se ha copiado.

use std::path::PathBuf;

/// Tope de un texto (con su HTML, si lo trae).
pub const MAX_TEXTO: usize = 5 * 1024 * 1024;
/// Tope de una imagen ya comprimida en PNG.
pub const MAX_IMAGEN: usize = 30 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Texto,
    Comando,
    Enlace,
    Html,
    Imagen,
    Audio,
    Archivo,
}

/// Algo recién copiado, todavía sin guardar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nuevo {
    Texto(String),
    Html { html: String, texto: String },
    Imagen { png: Vec<u8>, ancho: u32, alto: u32 },
    Archivos(Vec<PathBuf>),
}

/// Programas que casi nunca empiezan una frase corriente.
const PROGRAMAS: &[&str] = &[
    "docker",
    "docker-compose",
    "podman",
    "kubectl",
    "helm",
    "terraform",
    "cargo",
    "rustup",
    "rustc",
    "npm",
    "npx",
    "pnpm",
    "yarn",
    "bun",
    "deno",
    "node",
    "nvm",
    "pip",
    "pip3",
    "pipx",
    "uv",
    "uvx",
    "poetry",
    "python",
    "python3",
    "py",
    "conda",
    "pytest",
    "ruff",
    "gh",
    "ssh",
    "scp",
    "rsync",
    "curl",
    "wget",
    "winget",
    "choco",
    "scoop",
    "sudo",
    "apt",
    "apt-get",
    "brew",
    "systemctl",
    "journalctl",
    "chmod",
    "chown",
    "mkdir",
    "grep",
    "rg",
    "sed",
    "awk",
    "tar",
    "cd",
    "ls",
    "rm",
    "cp",
    "mv",
    "psql",
    "mysql",
    "sqlite3",
    "redis-cli",
    "ffmpeg",
    "dotnet",
    "mvn",
    "gradle",
    "java",
    "javac",
    "ollama",
    "code",
    "nano",
    "vim",
    "wsl",
    "ipconfig",
    "ping",
    "netstat",
    "taskkill",
    "robocopy",
    "export",
];

/// Programas cuyo nombre también es una palabra corriente: hace falta otra pista.
const AMBIGUOS: &[(&str, &[&str])] = &[
    (
        "git",
        &[
            "add",
            "bisect",
            "blame",
            "branch",
            "checkout",
            "cherry-pick",
            "clean",
            "clone",
            "commit",
            "config",
            "diff",
            "fetch",
            "init",
            "log",
            "merge",
            "mv",
            "pull",
            "push",
            "rebase",
            "reflog",
            "remote",
            "reset",
            "restore",
            "revert",
            "rm",
            "show",
            "stash",
            "status",
            "submodule",
            "switch",
            "tag",
            "worktree",
        ],
    ),
    ("go", &["build", "run", "test", "mod", "get", "install", "fmt", "vet", "generate", "env", "version"]),
    ("find", &[]),
    ("make", &["all", "build", "clean", "install", "test", "run"]),
];

const AUDIO: &[&str] = &["mp3", "wav", "m4a", "ogg", "opus", "flac", "aac", "wma"];

pub fn clasificar(n: &Nuevo) -> Tipo {
    match n {
        Nuevo::Texto(t) => del_texto(t),
        Nuevo::Html { html, texto } => match del_texto(texto) {
            Tipo::Texto if tiene_estructura(html) => Tipo::Html,
            otro => otro,
        },
        Nuevo::Imagen { .. } => Tipo::Imagen,
        Nuevo::Archivos(r) => match r.as_slice() {
            [uno] if uno.extension().is_some_and(|e| AUDIO.iter().any(|a| e.eq_ignore_ascii_case(a))) => Tipo::Audio,
            _ => Tipo::Archivo,
        },
    }
}

fn del_texto(t: &str) -> Tipo {
    match t.trim() {
        t if es_enlace(t) => Tipo::Enlace,
        t if es_comando(t) => Tipo::Comando,
        _ => Tipo::Texto,
    }
}

/// Si el HTML dice algo que el texto plano pierde: tablas, listas, títulos, enlaces…
fn tiene_estructura(html: &str) -> bool {
    const ETIQUETAS: &[&str] =
        &["table", "ul", "ol", "a", "b", "strong", "i", "em", "h1", "h2", "h3", "h4", "h5", "h6", "img", "blockquote"];
    html.split('<').skip(1).any(|r| {
        let nombre = r.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
        ETIQUETAS.iter().any(|e| nombre.eq_ignore_ascii_case(e))
    })
}

fn es_enlace(t: &str) -> bool {
    let resto = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://"));
    resto.is_some_and(|r| !r.is_empty() && !r.contains(char::is_whitespace))
}

fn es_comando(t: &str) -> bool {
    if t.contains('\n') || t.ends_with('.') && !t.ends_with(" .") {
        return false;
    }
    let mut palabras = t.split_whitespace();
    let (Some(programa), segunda) = (palabras.next(), palabras.next()) else { return false };
    if let Some((_, ordenes)) = AMBIGUOS.iter().find(|(p, _)| *p == programa) {
        return segunda.is_some_and(|s| ordenes.contains(&s) || s.starts_with(['-', '.', '/']));
    }
    PROGRAMAS.contains(&programa)
}

/// Si entra en los topes; lo que no cabe no se registra.
pub fn cabe(n: &Nuevo) -> bool {
    match n {
        Nuevo::Texto(t) => t.len() <= MAX_TEXTO,
        Nuevo::Html { html, texto } => html.len() + texto.len() <= MAX_TEXTO,
        Nuevo::Imagen { png, .. } => png.len() <= MAX_IMAGEN,
        Nuevo::Archivos(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texto(t: &str) -> Tipo {
        clasificar(&Nuevo::Texto(t.into()))
    }

    fn archivos(r: &[&str]) -> Tipo {
        clasificar(&Nuevo::Archivos(r.iter().map(PathBuf::from).collect()))
    }

    #[test]
    fn clasifica_lo_copiado() {
        for c in [
            "docker compose up -d --build",
            "cargo test",
            "git log --oneline | head",
            "npm run dev",
            "  git status\n",
            "make -j4",
            "find . -name '*.rs'",
        ] {
            assert_eq!(texto(c), Tipo::Comando, "{c}");
        }
        for e in ["https://slint.dev/docs", " http://localhost:3000/ \n"] {
            assert_eq!(texto(e), Tipo::Enlace, "{e}");
        }
        for t in [
            "Hola, ¿cómo estás?",
            "git es una herramienta muy útil para trabajar en equipo.",
            "visita https://slint.dev hoy",
            "make sure to call me",
            "docker está caído.",
            "cargo test\ncargo build",
            "https://",
            "",
        ] {
            assert_eq!(texto(t), Tipo::Texto, "{t}");
        }
        for ext in ["mp3", "wav", "m4a", "ogg", "opus", "flac", "aac", "wma", "MP3"] {
            assert_eq!(archivos(&[&format!("C:/a/nota.{ext}")]), Tipo::Audio, "{ext}");
        }
        assert_eq!(archivos(&["informe.pdf"]), Tipo::Archivo);
        assert_eq!(archivos(&["a.mp3", "b.mp3"]), Tipo::Archivo);
        assert_eq!(clasificar(&Nuevo::Html { html: "<b>a</b>".into(), texto: "a".into() }), Tipo::Html);
        assert_eq!(clasificar(&Nuevo::Imagen { png: vec![], ancho: 1, alto: 1 }), Tipo::Imagen);
    }

    /// Los navegadores ponen HTML con todo lo que se copia, aunque sea texto corriente.
    #[test]
    fn el_html_sin_estructura_cuenta_por_su_texto() {
        let html = |h: &str, t: &str| clasificar(&Nuevo::Html { html: h.into(), texto: t.into() });
        let estilo = |t: &str| format!("<meta charset='utf-8'><span style=\"color: red\">{t}</span>");
        assert_eq!(html(&estilo("cargo test"), "cargo test"), Tipo::Comando);
        assert_eq!(html(&estilo("https://slint.dev"), "https://slint.dev"), Tipo::Enlace);
        assert_eq!(html(&estilo("hola a todos"), "hola a todos"), Tipo::Texto);
        assert_eq!(html("<pre><code>npm run dev</code></pre>", "npm run dev"), Tipo::Comando);
        for h in ["<TABLE border=1><tr></table>", "<ul><li>a</ul>", "<p>a <strong>b</strong></p>", "<h2>a</h2>"] {
            assert_eq!(html(h, "a b"), Tipo::Html, "{h}");
        }
    }

    #[test]
    fn respeta_los_topes() {
        assert!(cabe(&Nuevo::Texto("a".repeat(5 * 1024 * 1024))));
        assert!(!cabe(&Nuevo::Texto("a".repeat(5 * 1024 * 1024 + 1))));
        let img = |n| Nuevo::Imagen { png: vec![0; n], ancho: 1, alto: 1 };
        assert!(cabe(&img(30 * 1024 * 1024)));
        assert!(!cabe(&img(30 * 1024 * 1024 + 1)));
    }
}
