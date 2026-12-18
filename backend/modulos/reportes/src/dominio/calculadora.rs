//! CAL-05 · Las cifras reales con las que se llena la calculadora (fase 10, lo que se toma de Optimux): de los pedidos
//! creados en el periodo, en cada moneda (nunca se mezclan, ADR 0014):
//!
//! - **% de confirmación** = confirmados ÷ decididos (confirmados + cancelados). Los pendientes todavía no dicen
//!   nada: contarlos bajaría la cifra en los días recientes. «Confirmados» es lo mismo que en el tablero: todo lo
//!   que avanzó (ni pendiente ni cancelado).
//! - **% de entrega** = entregados ÷ terminados (entregados, devueltos y perdidos), la efectividad de ENV-10. Lo que
//!   sigue en camino no cuenta todavía.
//! - **Precio promedio**, **flete promedio** y, desde la fase 11, **costo promedio** del producto: de los confirmados
//!   que tienen cada dato, en la unidad menor de la moneda, redondeados (`dominio/dinero.rs`).
//!
//! Los porcentajes van con un decimal, redondeados como los del tablero.

use super::PorGrupo;
use super::dinero::PedidosDeMoneda;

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
    /// El costo del producto de un pedido, en la unidad menor. `None` sin confirmados con costo.
    pub(crate) costo_promedio: Option<i64>,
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

/// Las cifras reales de los pedidos de una moneda. `None` si trae un grupo que no se conoce.
pub(crate) fn cifras(p: &PedidosDeMoneda) -> Option<CifrasReales> {
    let g = p.conteos()?;
    let confirmados = p.confirmados();
    Some(CifrasReales {
        moneda: p.moneda.clone(),
        grupos: g,
        confirmacion: porcentaje(g.confirmados(), g.confirmados() + g.cancelado),
        entrega: porcentaje(g.entregado, terminados(&g)),
        precio_promedio: confirmados.ticket_promedio(),
        flete_promedio: confirmados.flete_promedio(),
        costo_promedio: confirmados.costo_promedio(),
    })
}

#[cfg(test)]
mod pruebas {
    use std::collections::BTreeMap;

    use super::*;
    use crate::dominio::dinero::{Sumas, avanzo};

    /// Los pedidos de una moneda: por grupo, cuántos, su valor, su flete y su costo (todos con flete).
    fn pedidos(grupos: &[(&str, u32, i64, i64, Option<i64>)]) -> PedidosDeMoneda {
        let mut mapa = BTreeMap::new();
        for (grupo, n, valor, flete, costo) in grupos {
            mapa.insert(
                (*grupo).to_owned(),
                Sumas {
                    pedidos: *n,
                    valor: *valor,
                    flete: *flete,
                    con_flete: *n,
                    costo: costo.unwrap_or(0),
                    con_costo: if costo.is_some() { *n } else { 0 },
                    ..Sumas::default()
                },
            );
        }
        PedidosDeMoneda {
            moneda: "COP".into(),
            grupos: mapa,
        }
    }

    #[test]
    fn la_confirmacion_es_de_los_decididos_y_la_entrega_de_los_terminados() {
        // 10 creados: 2 pendientes, 2 cancelados, 1 por despachar, 1 en camino, 3 entregados y 1 devuelto.
        let p = pedidos(&[
            ("pendiente_confirmacion", 2, 200_000, 40_000, Some(80_000)),
            ("cancelado", 2, 180_000, 40_000, Some(72_000)),
            ("por_despachar", 1, 100_000, 22_000, Some(40_000)),
            ("en_camino", 1, 100_000, 22_000, Some(40_000)),
            ("entregado", 3, 300_000, 66_000, Some(120_000)),
            ("devolucion", 1, 100_000, 22_000, None),
        ]);
        let c = cifras(&p).unwrap();
        assert_eq!(c.decididos(), 8);
        assert_eq!(c.terminados(), 4);
        // 6 de 8 decididos; 3 de 4 terminados.
        assert_eq!(c.confirmacion, Some(75.0));
        assert_eq!(c.entrega, Some(75.0));
        assert_eq!(c.precio_promedio, Some(100_000));
        assert_eq!(c.flete_promedio, Some(22_000));
        // El costo, de los 5 confirmados que lo tienen: 200.000 ÷ 5.
        assert_eq!(c.costo_promedio, Some(40_000));
    }

    #[test]
    fn los_porcentajes_van_con_un_decimal_y_los_promedios_redondeados() {
        // 3 confirmados (2 entregados y el perdido) de 4 decididos; 2 entregados de 3 terminados (el perdido cuenta).
        let p = pedidos(&[
            ("cancelado", 1, 50_000, 10_000, None),
            ("entregado", 2, 66_667, 33_333, None),
            ("indemnizado_perdido", 1, 33_334, 16_667, None),
        ]);
        let c = cifras(&p).unwrap();
        assert_eq!(c.confirmacion, Some(75.0));
        assert_eq!(c.entrega, Some(66.7));
        // 100.001 ÷ 3 = 33.333,67 → 33.334; 50.000 ÷ 3 = 16.666,67 → 16.667.
        assert_eq!(c.precio_promedio, Some(33_334));
        assert_eq!(c.flete_promedio, Some(16_667));
        assert_eq!(c.costo_promedio, None);
    }

    #[test]
    fn sin_decididos_ni_terminados_no_hay_cifras() {
        let c = cifras(&pedidos(&[("pendiente_confirmacion", 4, 400_000, 80_000, None)])).unwrap();
        assert_eq!((c.confirmacion, c.entrega), (None, None));
        assert_eq!((c.precio_promedio, c.flete_promedio), (None, None));

        // Confirmados sin terminar: hay confirmación y precio, pero no entrega.
        let c = cifras(&pedidos(&[("en_camino", 2, 200_000, 0, None)])).unwrap();
        assert_eq!(c.confirmacion, Some(100.0));
        assert_eq!(c.entrega, None);
        assert_eq!(c.precio_promedio, Some(100_000));
        // Un grupo que no se conoce no da cifras.
        assert_eq!(cifras(&pedidos(&[("otro", 1, 1, 1, None)])), None);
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
