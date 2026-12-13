//! REP-06 · La efectividad real: de los pedidos que confirmó cada persona, cuántos se entregaron.
//!
//! - **Confirmados de una persona**: los pedidos que salieron de pendiente como confirmados con su marca (la
//!   atribución de GES-08: lo que de verdad pasó en Dropi, no solo el botón). Cada pedido cuenta una vez: en su
//!   última salida confirmada (si volvió a pendiente y otra persona lo confirmó, es de esa otra) y en el día de esa
//!   salida. Las salidas que nadie marcó van a «sin marcar».
//! - **Cómo va**: el estado de hoy del pedido. Entregado; devuelto; perdido (indemnizado o perdido); cancelado
//!   después de confirmarlo; o en curso (por despachar, en camino, en oficina, en novedad, de nuevo pendiente o sin
//!   un estado conocido).
//! - **Efectividad real**: entregados ÷ terminados (entregados, devueltos, perdidos y cancelados después). Los que
//!   siguen en curso no cuentan todavía.
//!
//! Los pedidos retirados no cuentan: no se sabe cómo terminaron.

use std::ops::AddAssign;

use super::PorGrupo;

/// Cómo van unos pedidos confirmados.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Efectividad {
    pub(crate) confirmados: u32,
    pub(crate) entregados: u32,
    pub(crate) devueltos: u32,
    /// Indemnizados o perdidos.
    pub(crate) perdidos: u32,
    /// Cancelados después de confirmarlos.
    pub(crate) cancelados: u32,
    /// Por despachar, en camino, en oficina, en novedad, de nuevo pendientes o sin un estado conocido.
    pub(crate) en_curso: u32,
}

impl Efectividad {
    /// Unos pedidos confirmados, por su grupo de hoy.
    pub(crate) fn de(g: &PorGrupo) -> Self {
        Self {
            confirmados: g.total(),
            entregados: g.entregado,
            devueltos: g.devolucion,
            perdidos: g.indemnizado_perdido,
            cancelados: g.cancelado,
            en_curso: g.pendiente_confirmacion
                + g.por_despachar
                + g.en_camino
                + g.en_oficina
                + g.novedad
                + g.sin_estado,
        }
    }

    /// Entregados, devueltos, perdidos y cancelados después.
    pub(crate) fn terminados(&self) -> u32 {
        self.entregados + self.devueltos + self.perdidos + self.cancelados
    }

    /// Entregados ÷ terminados; sin terminados, `None`.
    pub(crate) fn real(&self) -> Option<f64> {
        let terminados = self.terminados();
        (terminados > 0).then(|| f64::from(self.entregados) / f64::from(terminados))
    }
}

impl AddAssign for Efectividad {
    fn add_assign(&mut self, otra: Self) {
        self.confirmados += otra.confirmados;
        self.entregados += otra.entregados;
        self.devueltos += otra.devueltos;
        self.perdidos += otra.perdidos;
        self.cancelados += otra.cancelados;
        self.en_curso += otra.en_curso;
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn grupos(lista: &[(&str, u32)]) -> PorGrupo {
        let mut g = PorGrupo::default();
        for (grupo, n) in lista {
            assert!(g.sumar(grupo, *n), "{grupo}");
        }
        g
    }

    #[test]
    fn la_efectividad_real_es_lo_entregado_de_lo_que_termino() {
        let e = Efectividad::de(&grupos(&[
            ("entregado", 6),
            ("devolucion", 1),
            ("indemnizado_perdido", 1),
            ("cancelado", 2),
            ("por_despachar", 3),
            ("en_camino", 2),
            ("novedad", 1),
            ("pendiente_confirmacion", 1),
        ]));
        assert_eq!(
            e,
            Efectividad {
                confirmados: 17,
                entregados: 6,
                devueltos: 1,
                perdidos: 1,
                cancelados: 2,
                en_curso: 7,
            }
        );
        assert_eq!(e.terminados(), 10);
        assert_eq!(e.real(), Some(0.6));
    }

    #[test]
    fn sin_terminados_no_hay_efectividad_todavia() {
        let e = Efectividad::de(&grupos(&[("en_camino", 4), ("sin_estado", 1)]));
        assert_eq!((e.confirmados, e.en_curso, e.terminados()), (5, 5, 0));
        assert_eq!(e.real(), None);
        assert_eq!(Efectividad::default().real(), None);
    }

    #[test]
    fn se_suman_las_de_varias_personas() {
        let mut equipo = Efectividad::de(&grupos(&[("entregado", 2), ("devolucion", 2)]));
        equipo += Efectividad::de(&grupos(&[("entregado", 1), ("en_oficina", 1)]));
        assert_eq!(
            (
                equipo.confirmados,
                equipo.entregados,
                equipo.devueltos,
                equipo.en_curso
            ),
            (6, 3, 2, 1)
        );
        assert_eq!(equipo.real(), Some(0.6));
    }
}
