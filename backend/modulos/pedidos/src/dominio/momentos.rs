//! LOG-02 · Los momentos de un pedido: cuándo se confirmó, salió, se entregó y se devolvió, según su historial completo
//! en el origen. De ellos salen los tiempos de la logística y los días hasta entregar de cada ciudad (ENV-10). Regla
//! pura: sin SQL.

use jiff::Timestamp;

use super::Grupo;

/// `None`: todavía no pasó, o el historial no lo dice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Momentos {
    /// Cuando salió de pendiente hacia un grupo que no es cancelado (`None` si nunca estuvo pendiente).
    pub(crate) confirmado: Option<Timestamp>,
    /// La primera vez en camino, en oficina o en novedad: ya lo tenía la transportadora.
    pub(crate) despachado: Option<Timestamp>,
    pub(crate) entregado: Option<Timestamp>,
    pub(crate) devuelto: Option<Timestamp>,
}

impl Momentos {
    /// Los del historial: el grupo de cada estado (el de la empresa) y su hora, en cualquier orden.
    pub(crate) fn del_historial(entradas: &[(Grupo, Timestamp)]) -> Self {
        let primera = |cumple: &dyn Fn(Grupo, Timestamp) -> bool| {
            entradas
                .iter()
                .filter(|(grupo, en)| cumple(*grupo, *en))
                .map(|(_, en)| *en)
                .min()
        };
        let pendiente = primera(&|g, _| g == Grupo::PendienteConfirmacion);
        Self {
            confirmado: pendiente.and_then(|desde| {
                primera(&|g, en| en >= desde && !matches!(g, Grupo::PendienteConfirmacion | Grupo::Cancelado))
            }),
            despachado: primera(&|g, _| matches!(g, Grupo::EnCamino | Grupo::EnOficina | Grupo::Novedad)),
            entregado: primera(&|g, _| g == Grupo::Entregado),
            devuelto: primera(&|g, _| g == Grupo::Devolucion),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;

    fn el(dia: i8, hora: i8) -> Timestamp {
        format!("2026-11-{dia:02}T{hora:02}:00:00Z").parse().unwrap()
    }

    #[test]
    fn cada_momento_es_la_primera_vez_que_paso_aunque_el_historial_llegue_desordenado() {
        let m = Momentos::del_historial(&[
            (Grupo::Entregado, el(6, 15)),
            (Grupo::PendienteConfirmacion, el(1, 9)),
            (Grupo::Novedad, el(4, 11)),
            (Grupo::PorDespachar, el(1, 12)),
            (Grupo::EnCamino, el(5, 8)),
            (Grupo::EnCamino, el(2, 18)),
        ]);
        assert_eq!(
            m,
            Momentos {
                confirmado: Some(el(1, 12)),
                despachado: Some(el(2, 18)),
                entregado: Some(el(6, 15)),
                devuelto: None,
            }
        );
    }

    #[test]
    fn solo_se_confirma_lo_que_estuvo_pendiente_y_no_se_cancelo() {
        let cancelado = [
            (Grupo::PendienteConfirmacion, el(1, 9)),
            (Grupo::Cancelado, el(1, 10)),
        ];
        assert_eq!(Momentos::del_historial(&cancelado), Momentos::default());

        // Lo cancelaron y lo retomaron: se confirmó cuando siguió su camino.
        let retomado = [cancelado[0], cancelado[1], (Grupo::PorDespachar, el(2, 7))];
        assert_eq!(Momentos::del_historial(&retomado).confirmado, Some(el(2, 7)));

        // Creado ya confirmado en el origen: no hay nada que medir hasta confirmar, pero sí desde que salió.
        let directo = Momentos::del_historial(&[
            (Grupo::PorDespachar, el(1, 9)),
            (Grupo::EnOficina, el(3, 9)),
            (Grupo::Devolucion, el(9, 9)),
        ]);
        assert_eq!(directo.confirmado, None);
        assert_eq!(
            (directo.despachado, directo.devuelto),
            (Some(el(3, 9)), Some(el(9, 9)))
        );
        assert_eq!(Momentos::del_historial(&[]), Momentos::default());
    }
}
