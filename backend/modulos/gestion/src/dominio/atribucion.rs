//! GES-08 · Atribución: cada vez que un pedido sale de «pendiente de confirmar» en Dropi, el resultado se le
//! atribuye a quien lo marcó en la plataforma, o queda «sin marcar». El resultado es el que muestra Dropi:
//! cancelado si lo cancelaron y confirmado si avanzó a cualquier otro grupo (como el sistema anterior).

use super::pedido::CANCELADO;
use super::{Gestion, Resultado};

/// Lo que hizo Dropi con un pedido que salió de pendiente, según su grupo nuevo.
pub(crate) fn resultado_de_la_salida(grupo_nuevo: &str) -> Resultado {
    if grupo_nuevo == CANCELADO {
        Resultado::Cancelado
    } else {
        Resultado::Confirmado
    }
}

/// La marca a la que se atribuye una salida: la última marca vigente del pedido (las gestiones vienen en
/// orden). No importa la hora: quien confirma en dropi.co suele marcar en la plataforma un momento después.
pub(crate) fn marca_a_atribuir(gestiones: &[Gestion]) -> Option<&Gestion> {
    gestiones.iter().rev().find(|g| g.resultado.es_marca())
}

/// Al anular la marca `anulada` de una salida, la salida pasa a la marca que habría tenido sin ella: la última
/// vigente registrada antes (las que llegaron después eran para otra salida). `vigentes`: las gestiones que
/// quedan, en orden.
pub(crate) fn marca_sin<'a>(vigentes: &'a [Gestion], anulada: &Gestion) -> Option<&'a Gestion> {
    vigentes
        .iter()
        .rev()
        .filter(|g| (g.registrada_en, g.id) < (anulada.registrada_en, anulada.id))
        .find(|g| g.resultado.es_marca())
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;
    use crate::dominio::gestion::pruebas::gestion;

    #[test]
    fn cancelado_si_dropi_lo_cancelo_y_confirmado_si_avanzo() {
        assert_eq!(resultado_de_la_salida("cancelado"), Resultado::Cancelado);
        for grupo in ["por_despachar", "en_camino", "entregado", "sin_estado"] {
            assert_eq!(resultado_de_la_salida(grupo), Resultado::Confirmado, "{grupo}");
        }
    }

    #[test]
    fn la_ultima_marca_aunque_despues_haya_otra_gestion() {
        let dia = date(2026, 12, 4);
        let gestiones = [
            gestion(1, Resultado::Cancelado, dia, 8),
            gestion(2, Resultado::Confirmado, dia, 9),
            gestion(3, Resultado::Aviso2, dia, 10),
        ];
        assert_eq!(marca_a_atribuir(&gestiones).map(|g| g.id), Some(2));
        assert_eq!(
            marca_a_atribuir(&gestiones[2..]),
            None,
            "sin marca: queda sin marcar"
        );
    }

    #[test]
    fn al_anular_una_marca_queda_la_anterior_o_ninguna() {
        let dia = date(2026, 12, 4);
        let primera = gestion(1, Resultado::Cancelado, dia, 8);
        let anulada = gestion(2, Resultado::Confirmado, dia, 9);
        let despues = gestion(3, Resultado::Confirmado, dia, 11);
        let vigentes = [primera.clone(), despues];
        assert_eq!(marca_sin(&vigentes, &anulada), Some(&primera));
        assert_eq!(
            marca_sin(&vigentes[1..], &anulada),
            None,
            "la de después era para otra salida"
        );
    }
}
