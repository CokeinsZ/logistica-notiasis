//! PED-06 · Quitar los pedidos que el origen ya no trae. La regla del 70 % del sistema actual: un pedido
//! guardado que no llegó se retira solo si, ese día, el origen trajo al menos el 70 % de lo guardado. Así
//! una respuesta incompleta (Dropi a medias) nunca borra un día.

/// Si con lo que trajo el origen para un día se pueden retirar los que faltan.
pub(crate) fn se_puede_retirar(traidos: usize, guardados: usize) -> bool {
    // traidos ≥ 0,7 × guardados, en enteros.
    traidos > 0 && traidos * 10 >= guardados * 7
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn retira_solo_si_llego_al_menos_el_70_por_ciento() {
        assert!(se_puede_retirar(10, 10));
        assert!(se_puede_retirar(7, 10));
        assert!(!se_puede_retirar(6, 10), "una respuesta a medias no borra el día");
        assert!(se_puede_retirar(12, 10), "llegaron más de los guardados");
        assert!(se_puede_retirar(1, 1));
    }

    #[test]
    fn un_dia_que_llega_vacio_nunca_retira() {
        assert!(!se_puede_retirar(0, 0));
        assert!(!se_puede_retirar(0, 3));
    }
}
