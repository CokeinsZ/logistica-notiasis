//! La pausa de una cuenta tras fallas seguidas (DRO-11): a la 5.ª falla seguida se pausa 15 minutos y se avisa
//! a los administradores de su empresa; las demás cuentas siguen. Una vuelta correcta pone la cuenta en cero.

use jiff::SignedDuration;

pub(crate) const FALLAS_PARA_PAUSAR: u16 = 5;
pub(crate) const PAUSA: SignedDuration = SignedDuration::from_mins(15);

/// Qué hacer tras una vuelta fallida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TrasFallar {
    pub(crate) fallos_seguidos: u16,
    pub(crate) pausar: bool,
}

pub(crate) fn tras_fallar(fallos_antes: u16) -> TrasFallar {
    let fallos = fallos_antes.saturating_add(1);
    if fallos >= FALLAS_PARA_PAUSAR {
        // Al reanudar empieza de cero: otras 5 fallas para la siguiente pausa.
        TrasFallar {
            fallos_seguidos: 0,
            pausar: true,
        }
    } else {
        TrasFallar {
            fallos_seguidos: fallos,
            pausar: false,
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn a_la_quinta_falla_seguida_se_pausa_y_vuelve_a_contar() {
        let mut fallos = 0;
        let mut pausas = Vec::new();
        for _ in 0..10 {
            let t = tras_fallar(fallos);
            fallos = t.fallos_seguidos;
            pausas.push(t.pausar);
        }
        assert_eq!(
            pausas,
            [false, false, false, false, true, false, false, false, false, true]
        );
    }
}
