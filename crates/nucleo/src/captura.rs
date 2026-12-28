//! Lo que hace falta para pasar a texto lo que suena: qué se elige, cómo se llama y qué dice
//! el archivo de una reunión.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Modo {
    #[default]
    Portapapeles,
    Reunion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Escucha {
    Pc,
    Microfono,
    Ambos,
}

/// De dónde sale una frase: del PC, los demás; del micrófono, el usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quien {
    Pc,
    Microfono,
}

/// De qué lado del borde de arriba cuelga el marcador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Lado {
    #[default]
    Izquierda,
    Derecha,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frase {
    pub quien: Quien,
    /// Desde que empezó la captura, sin contar las pausas.
    pub inicio_ms: u64,
    pub texto: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AjustesCaptura {
    pub modo: Modo,
    pub escucha_portapapeles: Escucha,
    pub escucha_reunion: Escucha,
    /// En minutos: 1, 3 o 5.
    pub tope: u8,
    /// En segundos: 15, 30 o 60.
    pub cada: u8,
    /// `None` es el Escritorio.
    pub carpeta: Option<PathBuf>,
    /// Empezar con el marcador en lugar del indicador.
    pub marcador: bool,
    pub lado: Lado,
    /// Dónde se dejó el marcador, de 0 a 1 a lo ancho del monitor.
    pub sitio: Option<f32>,
}

impl Default for AjustesCaptura {
    fn default() -> AjustesCaptura {
        AjustesCaptura {
            modo: Modo::default(),
            escucha_portapapeles: Escucha::Pc,
            escucha_reunion: Escucha::Ambos,
            tope: 5,
            cada: 30,
            carpeta: None,
            marcador: false,
            lado: Lado::default(),
            sitio: None,
        }
    }
}

impl AjustesCaptura {
    /// Qué se escucha en el modo elegido.
    pub fn escucha(&self) -> Escucha {
        match self.modo {
            Modo::Portapapeles => self.escucha_portapapeles,
            Modo::Reunion => self.escucha_reunion,
        }
    }

    /// Lo que alguien haya cambiado a mano en el archivo vuelve a lo que se ofrece.
    pub(crate) fn limitar(&mut self) {
        if ![1, 3, 5].contains(&self.tope) {
            self.tope = 5;
        }
        if ![15, 30, 60].contains(&self.cada) {
            self.cada = 30;
        }
        self.sitio = self.sitio.map(|s| s.clamp(0.0, 1.0));
    }
}

/// Con «(2)» y la extensión, cabe de sobra en lo que admite Windows.
const MAX_NOMBRE: usize = 120;

/// Un nombre que Windows admite para un archivo, o `None` si queda vacío.
pub fn nombre_valido(escrito: &str) -> Option<String> {
    let mal = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    let limpio: String = escrito.trim().chars().map(|c| if mal(c) { '-' } else { c }).take(MAX_NOMBRE).collect();
    // Windows se come los puntos y los espacios del final.
    let limpio = limpio.trim_end_matches(['.', ' ']);
    if limpio.is_empty() {
        return None;
    }
    let (base, resto) = limpio.split_at(limpio.find('.').unwrap_or(limpio.len()));
    Some(if reservado(base.trim_end()) { format!("{base}-{resto}") } else { limpio.into() })
}

/// Los nombres que Windows se queda para sus dispositivos.
fn reservado(n: &str) -> bool {
    let n = n.to_uppercase();
    let con_numero = |p: &str| n.strip_prefix(p).is_some_and(|r| r.chars().count() == 1 && "123456789¹²³".contains(r));
    ["CON", "PRN", "AUX", "NUL"].contains(&n.as_str()) || con_numero("COM") || con_numero("LPT")
}

/// El primer nombre libre en la carpeta. `dia` es año, mes y día.
pub fn ruta_libre(carpeta: &Path, nombre: Option<&str>, dia: (u16, u8, u8)) -> PathBuf {
    let (ano, mes, d) = dia;
    let como = |n: u32| match nombre {
        None => format!("Reunión {n} - {d:02}-{mes:02}-{:02}.md", ano % 100),
        Some(t) if n == 1 => format!("{t}.md"),
        Some(t) => format!("{t} ({n}).md"),
    };
    (1..).map(|n| carpeta.join(como(n))).find(|r| !r.exists()).unwrap_or_else(|| carpeta.join(como(1)))
}

/// Un instante, con la hora de aquí ya calculada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Momento {
    /// Año, mes y día.
    pub fecha: (u16, u8, u8),
    /// Hora y minuto.
    pub hora: (u8, u8),
    /// Milisegundos desde 1970.
    pub ms: u64,
}

impl Momento {
    /// La hora de aquí un rato después, con sus minutos: «15:30».
    fn hora_tras(&self, ms: u64) -> String {
        let minutos = u64::from(self.hora.0) * 60 + u64::from(self.hora.1);
        let m = minutos + (self.ms % 60_000 + ms) / 60_000;
        format!("{:02}:{:02}", m / 60 % 24, m % 60)
    }

    fn reloj(&self) -> String {
        self.hora_tras(0)
    }
}

/// Cada cuánto se pone la hora aunque no haya pausas.
const CADA_HORA: u64 = 5 * 60_000;

/// Una reunión en marcha y lo que se ha dicho en ella.
pub struct Reunion {
    titulo: String,
    inicio: Momento,
    modelo: String,
    idioma: String,
    /// Decir quién habla: solo si se graban las dos fuentes.
    separar: bool,
    frases: Vec<Frase>,
    /// Cuándo se paró y cuándo se siguió.
    pausas: Vec<(Momento, Option<Momento>)>,
}

impl Reunion {
    pub fn nueva(titulo: String, inicio: Momento, modelo: &str, idioma: &str, separar: bool) -> Reunion {
        let (modelo, idioma) = (modelo.into(), idioma.into());
        Reunion { titulo, inicio, modelo, idioma, separar, frases: Vec::new(), pausas: Vec::new() }
    }

    pub fn oir(&mut self, f: Frase) {
        // Las dos fuentes van a su ritmo: se dejan por la hora en que se dijeron.
        let sitio = self.frases.partition_point(|x| x.inicio_ms <= f.inicio_ms);
        self.frases.insert(sitio, f);
    }

    pub fn pausar(&mut self, a: Momento) {
        if self.pausas.last().is_none_or(|p| p.1.is_some()) {
            self.pausas.push((a, None));
        }
    }

    pub fn reanudar(&mut self, a: Momento) {
        if let Some((_, hasta @ None)) = self.pausas.last_mut() {
            *hasta = Some(a);
        }
    }

    /// Se acabó. Devuelve cuándo: si estaba en pausa, al empezar esa pausa, que ya no se anota.
    pub fn parar(&mut self, a: Momento) -> Momento {
        match self.pausas.pop_if(|p| p.1.is_none()) {
            Some((desde, _)) => desde,
            None => a,
        }
    }

    /// El archivo entero, en Markdown.
    pub fn texto(&self, ahora: Momento) -> String {
        const MESES: [&str; 12] = [
            "enero",
            "febrero",
            "marzo",
            "abril",
            "mayo",
            "junio",
            "julio",
            "agosto",
            "septiembre",
            "octubre",
            "noviembre",
            "diciembre",
        ];
        let (ano, mes, dia) = self.inicio.fecha;
        let mes = MESES[usize::from(mes.clamp(1, 12)) - 1];
        // Lo grabado hasta la última pausa abierta o hasta ahora.
        let fin = match self.pausas.last() {
            Some((desde, None)) => *desde,
            _ => ahora,
        };
        let mut s = format!(
            "# {}\n\n{dia} de {mes} de {ano}, {}. Duración: {}. {}, {}.\n",
            self.titulo,
            self.inicio.reloj(),
            duracion(self.grabado(fin, self.pausas.len())),
            self.modelo,
            self.idioma
        );
        let mut frases = self.frases.iter().peekable();
        // El tramo que se cuenta: a qué hora empezó y cuánto se llevaba grabado.
        let (mut tramo, mut antes) = (self.inicio, 0);
        for i in 0..=self.pausas.len() {
            let pausa = self.pausas.get(i);
            let hasta = pausa.map(|(desde, _)| self.grabado(*desde, i));
            let (mut hora, mut ultimo) = (None, None);
            while let Some(f) = frases.next_if(|f| hasta.is_none_or(|h| f.inicio_ms < h)) {
                if hora.is_none_or(|h| f.inicio_ms >= h + CADA_HORA) {
                    s.push_str(&format!("\n## {}\n", tramo.hora_tras(f.inicio_ms.saturating_sub(antes))));
                    (hora, ultimo) = (Some(f.inicio_ms), None);
                }
                if ultimo == Some(f.quien) || (ultimo.is_some() && !self.separar) {
                    // Sigue el mismo párrafo.
                    s.pop();
                    s.push(' ');
                } else {
                    s.push('\n');
                    if self.separar {
                        s.push_str(if f.quien == Quien::Pc { "**Otros:** " } else { "**Tú:** " });
                    }
                }
                ultimo = Some(f.quien);
                s.push_str(f.texto.trim());
                s.push('\n');
            }
            if let Some((desde, hasta)) = pausa {
                match hasta {
                    Some(h) => s.push_str(&format!("\n*Pausa de {} a {}*\n", desde.reloj(), h.reloj())),
                    None => s.push_str(&format!("\n*En pausa desde las {}*\n", desde.reloj())),
                }
                antes = self.grabado(*desde, i);
                tramo = hasta.unwrap_or(*desde);
            }
        }
        s
    }

    /// Lo grabado hasta un instante, en milisegundos, descontando las primeras `pausas`.
    fn grabado(&self, a: Momento, pausas: usize) -> u64 {
        let parado: u64 = self.pausas[..pausas].iter().filter_map(|(d, h)| h.map(|h| h.ms.saturating_sub(d.ms))).sum();
        a.ms.saturating_sub(self.inicio.ms).saturating_sub(parado)
    }
}

fn duracion(ms: u64) -> String {
    match ms / 60_000 {
        0 => "menos de 1 min".into(),
        m if m < 60 => format!("{m} min"),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{} h {} min", m / 60, m % 60),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use tempfile::TempDir;

    const MIN: u64 = 60_000;
    const DIA: (u16, u8, u8) = (2026, 12, 28);

    fn a(h: u8, m: u8) -> Momento {
        Momento { fecha: DIA, hora: (h, m), ms: (u64::from(h) * 60 + u64::from(m)) * MIN }
    }
    fn otros(inicio_ms: u64, t: &str) -> Frase {
        Frase { quien: Quien::Pc, inicio_ms, texto: t.into() }
    }
    fn tu(inicio_ms: u64, t: &str) -> Frase {
        Frase { quien: Quien::Microfono, inicio_ms, texto: t.into() }
    }
    fn reunion(separar: bool) -> Reunion {
        Reunion::nueva("Ventas".into(), a(15, 30), "TinyASR", "español", separar)
    }
    /// Lo que va después de la cabecera.
    fn cuerpo(r: &Reunion, ahora: Momento) -> String {
        r.texto(ahora).splitn(3, "\n\n").nth(2).unwrap_or_default().into()
    }

    #[test]
    fn los_nombres_se_arreglan() {
        assert_eq!(nombre_valido("  Ventas 3/4: plan?  ").as_deref(), Some("Ventas 3-4- plan-"));
        for vacio in ["", "...", "   ", " . . "] {
            assert_eq!(nombre_valido(vacio), None, "{vacio:?}");
        }
        for (de, a) in [
            ("CON", "CON-"),
            ("con.acta", "con-.acta"),
            ("lpt1", "lpt1-"),
            ("Contrato", "Contrato"),
            ("COM10", "COM10"),
            ("Acta. ", "Acta"),
            ("a\tb", "a-b"),
        ] {
            assert_eq!(nombre_valido(de).as_deref(), Some(a), "{de}");
        }
        assert_eq!(nombre_valido(&"ñ".repeat(300)).unwrap().chars().count(), 120);
        assert_eq!(nombre_valido(&format!("{} b", "a".repeat(119))).unwrap().len(), 119, "sin espacio al final");
    }

    #[test]
    fn se_busca_un_nombre_libre() {
        let d = TempDir::new().unwrap();
        let libre = |n| ruta_libre(d.path(), n, DIA).file_name().unwrap().to_string_lossy().into_owned();
        let usar = |n: String| fs::write(d.path().join(n), "").unwrap();
        assert_eq!(libre(None), "Reunión 1 - 28-12-26.md");
        usar(libre(None));
        assert_eq!(libre(None), "Reunión 2 - 28-12-26.md");
        assert_eq!(libre(Some("Ventas")), "Ventas.md");
        usar(libre(Some("Ventas")));
        assert_eq!(libre(Some("Ventas")), "Ventas (2).md");
        assert_eq!(ruta_libre(d.path(), None, (2027, 1, 2)), d.path().join("Reunión 1 - 02-01-27.md"));
    }

    #[test]
    fn el_texto_de_una_reunion() {
        let mut r = reunion(true);
        r.oir(otros(2_000, "Buenas tardes."));
        r.oir(tu(5_000, "Hola a todos."));
        r.pausar(a(15, 32));
        r.reanudar(a(15, 40));
        r.oir(otros(2 * MIN + 1_000, "Seguimos."));
        let esperado = "\
# Ventas

28 de diciembre de 2026, 15:30. Duración: 12 min. TinyASR, español.

## 15:30

**Otros:** Buenas tardes.

**Tú:** Hola a todos.

*Pausa de 15:32 a 15:40*

## 15:40

**Otros:** Seguimos.
";
        assert_eq!(r.texto(a(15, 50)), esperado);
    }

    #[test]
    fn las_frases_van_por_hora_y_se_juntan() {
        let mut r = reunion(true);
        r.oir(otros(9_000, "Tres."));
        r.oir(tu(4_000, "Dos."));
        r.oir(otros(1_000, "Uno."));
        r.oir(otros(12_000, "Cuatro."));
        assert_eq!(cuerpo(&r, a(15, 31)), "## 15:30\n\n**Otros:** Uno.\n\n**Tú:** Dos.\n\n**Otros:** Tres. Cuatro.\n");
        let mut r = reunion(false);
        r.oir(otros(1_000, "Uno."));
        r.oir(tu(2_000, "Dos."));
        assert_eq!(cuerpo(&r, a(15, 31)), "## 15:30\n\nUno. Dos.\n");
    }

    #[test]
    fn la_hora_se_repite_cada_cinco_minutos() {
        let mut r = reunion(false);
        for m in [0, 4, 5, 9, 11] {
            r.oir(otros(m * MIN, &format!("Min {m}.")));
        }
        assert_eq!(
            cuerpo(&r, a(15, 45)),
            "## 15:30\n\nMin 0. Min 4.\n\n## 15:35\n\nMin 5. Min 9.\n\n## 15:41\n\nMin 11.\n"
        );
        // Pasada la medianoche sigue teniendo sentido.
        let mut r = Reunion::nueva("x".into(), a(23, 58), "TinyASR", "español", false);
        r.oir(otros(3 * MIN, "Tarde."));
        assert_eq!(cuerpo(&r, a(23, 59)), "## 00:01\n\nTarde.\n");
    }

    #[test]
    fn las_pausas_se_anotan_y_no_cuentan() {
        let mut r = reunion(false);
        r.pausar(a(15, 32));
        r.pausar(a(15, 33));
        assert!(r.texto(a(16, 30)).contains("Duración: 2 min."), "en pausa no corre");
        assert!(r.texto(a(16, 30)).ends_with("\n\n*En pausa desde las 15:32*\n"));
        r.reanudar(a(15, 40));
        r.reanudar(a(15, 41));
        r.pausar(a(15, 42));
        r.reanudar(a(16, 42));
        let t = r.texto(a(17, 40));
        assert!(t.contains("Duración: 1 h 2 min."), "{t}");
        assert_eq!(cuerpo(&r, a(17, 40)), "*Pausa de 15:32 a 15:40*\n\n*Pausa de 15:42 a 16:42*\n");
        // La hora tras dos pausas: lo dicho a los 5 minutos de grabar.
        r.oir(otros(5 * MIN, "Hola."));
        assert!(r.texto(a(17, 40)).ends_with("## 16:43\n\nHola.\n"));
        // Parar en pausa: ni esa pausa se anota ni ese rato cuenta.
        r.pausar(a(16, 50));
        let fin = r.parar(a(17, 40));
        assert_eq!((fin, r.parar(a(17, 40))), (a(16, 50), a(17, 40)));
        assert!(r.texto(fin).ends_with("Hola.\n") && r.texto(fin).contains("Duración: 12 min."));
        assert_eq!(duracion(59_999) + &duracion(120 * MIN), "menos de 1 min2 h");
    }
}
