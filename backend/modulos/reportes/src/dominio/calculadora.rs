//! CAL-05 · Las cifras reales con las que se llena la calculadora (fase 10, lo que se toma de Optimux): de los pedidos
//! creados en el periodo, en cada moneda (nunca se mezclan, ADR 0014):
//!
//! - **% de confirmación** = confirmados ÷ decididos (confirmados + cancelados). Los pendientes todavía no dicen
//!   nada: contarlos bajaría la cifra en los días recientes. «Confirmados» es lo mismo que en el tablero: todo lo
//!   que avanzó (ni pendiente ni cancelado).
//! - **% de entrega** = entregados ÷ terminados (entregados, devueltos y perdidos), la efectividad de ENV-10. Lo que
//!   sigue en camino no cuenta todavía.
//! - **Precio promedio** y **flete promedio**: de los confirmados, en la unidad menor de la moneda, redondeados.
//!   Del flete de lo borrado antes del 18/12/2026 no se guardó la suma: esas filas no entran en su promedio.
//!
//! Los porcentajes van con un decimal, redondeados como los del tablero.

use super::PorGrupo;

/// Si un grupo cuenta como confirmado: lo que avanzó, como [`PorGrupo::confirmados`].
pub(crate) fn avanzo(grupo: &str) -> bool {
    !matches!(grupo, "pendiente_confirmacion" | "cancelado")
}

/// Los pedidos creados en el periodo en una moneda, por grupo, con las sumas de lo confirmado.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PedidosDeMoneda {
    pub(crate) moneda: String,
    pub(crate) grupos: PorGrupo,
    /// La suma de los totales de los confirmados, en la unidad menor.
    pub(crate) valor_confirmados: i64,
    /// La suma de los fletes de los confirmados que lo tienen guardado, en la unidad menor.
    pub(crate) flete_confirmados: i64,
    /// Cuántos confirmados tienen el flete guardado (todos, salvo lo borrado antes del 18/12/2026).
    pub(crate) confirmados_con_flete: u32,
}

/// Las cifras reales de una moneda.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CifrasReales {
    pub(crate) moneda: String,
    pub(crate) grupos: PorGrupo,
    /// Confirmados ÷ decididos, en %. `None` sin decididos.
    pub(crate) confirmacion: Option<f64>,
    /// Entregados ÷ terminados, en %. `None` sin terminados.
    pub(crate) entrega: Option<f64>,
    /// En la unidad menor. `None` sin confirmados.
    pub(crate) precio_promedio: Option<i64>,
    /// En la unidad menor. `None` sin confirmados con flete.
    pub(crate) flete_promedio: Option<i64>,
}

impl CifrasReales {
    /// Los que ya se confirmaron o se cancelaron.
    pub(crate) fn decididos(&self) -> u32 {
        self.grupos.confirmados() + self.grupos.cancelado
    }

    /// Los que ya llegaron a su fin con la transportadora.
    pub(crate) fn terminados(&self) -> u32 {
        terminados(&self.grupos)
    }
}

fn terminados(g: &PorGrupo) -> u32 {
    g.entregado + g.devolucion + g.indemnizado_perdido
}

/// La parte de un total en %, con un decimal (como `porcentaje` del tablero: 2 de 3 → 66,7).
fn porcentaje(parte: u32, total: u32) -> Option<f64> {
    (total > 0).then(|| (f64::from(parte) * 1000.0 / f64::from(total)).round() / 10.0)
}

/// El promedio redondeado al entero más cercano (la mitad hacia arriba).
fn promedio(suma: i64, n: u32) -> Option<i64> {
    if n == 0 {
        return None;
    }
    let n = i128::from(n);
    let redondeado = (2 * i128::from(suma) + n).div_euclid(2 * n);
    i64::try_from(redondeado).ok()
}

/// Las cifras reales de los pedidos de una moneda.
pub(crate) fn cifras(p: &PedidosDeMoneda) -> CifrasReales {
    let g = p.grupos;
    CifrasReales {
        moneda: p.moneda.clone(),
        grupos: g,
        confirmacion: porcentaje(g.confirmados(), g.confirmados() + g.cancelado),
        entrega: porcentaje(g.entregado, terminados(&g)),
        precio_promedio: promedio(p.valor_confirmados, g.confirmados()),
        flete_promedio: promedio(p.flete_confirmados, p.confirmados_con_flete),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pedidos(grupos: PorGrupo, valor: i64, flete: i64, con_flete: u32) -> PedidosDeMoneda {
        PedidosDeMoneda {
            moneda: "COP".into(),
            grupos,
            valor_confirmados: valor,
            flete_confirmados: flete,
            confirmados_con_flete: con_flete,
        }
    }

    #[test]
    fn la_confirmacion_es_de_los_decididos_y_la_entrega_de_los_terminados() {
        // 10 creados: 2 pendientes, 2 cancelados, 1 por despachar, 1 en camino, 3 entregados y 1 devuelto.
        let g = PorGrupo {
            pendiente_confirmacion: 2,
            cancelado: 2,
            por_despachar: 1,
            en_camino: 1,
            entregado: 3,
            devolucion: 1,
            ..PorGrupo::default()
        };
        let c = cifras(&pedidos(g, 600_000, 132_000, 6));
        assert_eq!(c.decididos(), 8);
        assert_eq!(c.terminados(), 4);
        // 6 de 8 decididos; 3 de 4 terminados.
        assert_eq!(c.confirmacion, Some(75.0));
        assert_eq!(c.entrega, Some(75.0));
        assert_eq!(c.precio_promedio, Some(100_000));
        assert_eq!(c.flete_promedio, Some(22_000));
    }

    #[test]
    fn los_porcentajes_van_con_un_decimal_y_los_promedios_redondeados() {
        let g = PorGrupo {
            cancelado: 1,
            entregado: 2,
            indemnizado_perdido: 1,
            ..PorGrupo::default()
        };
        // 3 confirmados (2 entregados y el perdido) de 4 decididos; 2 entregados de 3 terminados (el perdido cuenta).
        let c = cifras(&pedidos(g, 100_001, 50_000, 3));
        assert_eq!(c.confirmacion, Some(75.0));
        assert_eq!(c.entrega, Some(66.7));
        // 100.001 ÷ 3 = 33.333,67 → 33.334; 50.000 ÷ 3 = 16.666,67 → 16.667.
        assert_eq!(c.precio_promedio, Some(33_334));
        assert_eq!(c.flete_promedio, Some(16_667));
        // La mitad va hacia arriba.
        assert_eq!(promedio(5, 2), Some(3));
        assert_eq!(porcentaje(1, 8), Some(12.5));
    }

    #[test]
    fn sin_decididos_ni_terminados_no_hay_cifras() {
        let solo_pendientes = PorGrupo {
            pendiente_confirmacion: 4,
            ..PorGrupo::default()
        };
        let c = cifras(&pedidos(solo_pendientes, 0, 0, 0));
        assert_eq!((c.confirmacion, c.entrega), (None, None));
        assert_eq!((c.precio_promedio, c.flete_promedio), (None, None));

        // Confirmados sin terminar: hay confirmación y precio, pero no entrega.
        let en_camino = PorGrupo {
            en_camino: 2,
            ..PorGrupo::default()
        };
        let c = cifras(&pedidos(en_camino, 200_000, 0, 0));
        assert_eq!(c.confirmacion, Some(100.0));
        assert_eq!(c.entrega, None);
        assert_eq!(c.precio_promedio, Some(100_000));
        // Lo borrado antes del 18/12/2026 no tiene flete: no hay de dónde sacar el promedio.
        assert_eq!(c.flete_promedio, None);
    }

    #[test]
    fn avanzo_es_lo_mismo_que_los_confirmados_del_tablero() {
        let grupos = [
            "pendiente_confirmacion",
            "cancelado",
            "por_despachar",
            "en_camino",
            "en_oficina",
            "novedad",
            "entregado",
            "devolucion",
            "indemnizado_perdido",
            "sin_estado",
        ];
        let mut g = PorGrupo::default();
        let mut avanzaron = 0;
        for grupo in grupos {
            assert!(g.sumar(grupo, 1));
            if avanzo(grupo) {
                avanzaron += 1;
            }
        }
        assert_eq!(avanzaron, g.confirmados());
    }
}
