//! Qué caduca y cuándo. Lo fijado no se borra nunca.

use anyhow::Result;

use crate::{Ajustes, Historial, Limpieza};

const DIA: i64 = 24 * 60 * 60 * 1000;

/// La limpieza automática: al arrancar y cada hora. `sesion` es cuándo se inició la
/// sesión de Windows (0 si no se sabe). Quien llama debe guardar `a` después.
pub fn limpiar(h: &mut Historial, a: &mut Ajustes, ahora: i64, sesion: i64) -> Result<usize> {
    let otra = sesion != 0 && a.sesion != 0 && sesion != a.sesion;
    let n = match a.limpieza {
        Limpieza::AlApagar if otra => h.vaciar()?,
        Limpieza::AlApagar => 0,
        _ => limpiar_ahora(h, a, ahora)?,
    };
    // Se anota con cualquier opción: así, pasar a «Al apagar» no borra en el momento.
    if sesion != 0 {
        a.sesion = sesion;
    }
    Ok(n)
}

/// El botón «Limpiar ahora»: aplica la opción elegida sin esperar.
pub fn limpiar_ahora(h: &mut Historial, a: &Ajustes, ahora: i64) -> Result<usize> {
    match a.limpieza {
        Limpieza::AlApagar => h.vaciar(),
        Limpieza::CadaDia => h.borrar_antes_de(ahora - DIA),
        Limpieza::CadaDias(d) => h.borrar_antes_de(ahora - DIA * i64::from(d)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Nuevo;
    use tempfile::TempDir;

    const HORA: i64 = 60 * 60 * 1000;
    const AHORA: i64 = 100 * 24 * HORA;

    /// Un historial con un elemento por cada antigüedad en horas y uno fijado muy viejo.
    fn con(horas: &[i64]) -> (TempDir, Historial) {
        let d = TempDir::new().unwrap();
        let (mut h, _) = Historial::abrir(d.path()).unwrap();
        let id = h.agregar(Nuevo::Texto("fijado".into()), 0).unwrap().unwrap();
        h.fijar(id, true).unwrap();
        for i in horas {
            h.agregar(Nuevo::Texto(i.to_string()), AHORA - i * HORA).unwrap();
        }
        (d, h)
    }

    fn quedan(h: &Historial) -> Vec<String> {
        h.lista("", 100).unwrap().into_iter().map(|e| e.texto).collect()
    }

    fn ajustes(limpieza: Limpieza, sesion: i64) -> Ajustes {
        Ajustes { limpieza, sesion, ..Default::default() }
    }

    #[test]
    fn cada_dia_borra_lo_de_mas_de_24_horas() {
        let (_d, mut h) = con(&[23, 25]);
        assert_eq!(limpiar(&mut h, &mut ajustes(Limpieza::CadaDia, 1), AHORA, 1).unwrap(), 1);
        assert_eq!(quedan(&h), ["fijado", "23"]);
    }

    #[test]
    fn cada_varios_dias_respeta_el_numero() {
        let (_d, mut h) = con(&[71, 73]);
        assert_eq!(limpiar(&mut h, &mut ajustes(Limpieza::CadaDias(3), 1), AHORA, 1).unwrap(), 1);
        assert_eq!(quedan(&h), ["fijado", "71"]);
    }

    #[test]
    fn al_apagar_solo_borra_en_otra_sesion() {
        let (_d, mut h) = con(&[1, 900]);
        let mut a = ajustes(Limpieza::AlApagar, 5);
        assert_eq!(limpiar(&mut h, &mut a, AHORA, 5).unwrap(), 0);
        assert_eq!(limpiar(&mut h, &mut a, AHORA, 6).unwrap(), 2);
        assert_eq!((quedan(&h), a.sesion), (vec!["fijado".to_string()], 6));
    }

    #[test]
    fn la_primera_vez_no_borra() {
        let (_d, mut h) = con(&[1]);
        let mut a = ajustes(Limpieza::AlApagar, 0);
        assert_eq!(limpiar(&mut h, &mut a, AHORA, 6).unwrap(), 0);
        assert_eq!(a.sesion, 6);
        // Si Windows no dice la sesión, tampoco borra ni olvida la anterior.
        assert_eq!(limpiar(&mut h, &mut a, AHORA, 0).unwrap(), 0);
        assert_eq!(a.sesion, 6);
    }

    #[test]
    fn limpiar_ahora_sigue_la_regla() {
        let (_d, mut h) = con(&[1, 25]);
        assert_eq!(limpiar_ahora(&mut h, &ajustes(Limpieza::CadaDia, 1), AHORA).unwrap(), 1);
        assert_eq!(limpiar_ahora(&mut h, &ajustes(Limpieza::AlApagar, 1), AHORA).unwrap(), 1);
        assert_eq!(quedan(&h), ["fijado"]);
    }
}
