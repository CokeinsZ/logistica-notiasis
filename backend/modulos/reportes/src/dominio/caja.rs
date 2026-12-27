//! CAJ-03 · El resumen de caja del periodo (fase 14): lo que dejaron los pedidos creados en él, en una moneda.
//!
//! - **Ingreso**: la ganancia de los entregados (la exacta de Dropi o, mientras no llega, la estimada).
//! - **Devoluciones cobradas**: los fletes de los devueltos.
//! - **Utilidad recibida** = ingreso − devoluciones cobradas − costos del periodo (CAJ-01).
//! - **Utilidad proyectada** = la recibida + la de lo que todavía no termina (CAJ-02).
//! - **% sobre la inversión** = utilidad ÷ (administrativos + publicidad).
//!
//! Son los pedidos y no los movimientos de la cartera de Dropi: no dice cuánta plata hay hoy en la cuenta.

use super::costos::Costos;
use super::dinero::PedidosDeMoneda;
use super::proyeccion::Proyeccion;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Caja {
    pub(crate) ingreso: i64,
    pub(crate) devoluciones_cobradas: i64,
    pub(crate) costos: Costos,
    /// Lo que dejaría lo que no ha terminado. `None` sin proyección.
    pub(crate) por_recibir: Option<i64>,
    /// Los entregados sin ganancia (les falta el costo): el ingreso no los cuenta.
    pub(crate) entregados_sin_ganancia: u32,
}

impl Caja {
    pub(crate) fn de(p: &PedidosDeMoneda, costos: Costos, proyeccion: Option<&Proyeccion>) -> Self {
        let entregados = p.del_grupo("entregado");
        Self {
            ingreso: entregados.ganancia,
            devoluciones_cobradas: p.del_grupo("devolucion").flete,
            costos,
            por_recibir: proyeccion.map(Proyeccion::utilidad),
            entregados_sin_ganancia: entregados.pedidos - entregados.con_ganancia,
        }
    }

    pub(crate) fn utilidad_recibida(&self) -> i64 {
        self.ingreso - self.devoluciones_cobradas - self.costos.total()
    }

    pub(crate) fn utilidad_proyectada(&self) -> Option<i64> {
        self.por_recibir.map(|p| self.utilidad_recibida() + p)
    }

    /// Una utilidad sobre lo invertido, en %. `None` sin costos.
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn sobre_la_inversion(&self, utilidad: i64) -> Option<f64> {
        let inversion = self.costos.total();
        (inversion > 0).then(|| (utilidad as f64 * 1000.0 / inversion as f64).round() / 10.0)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::dominio::proyeccion::pruebas::{ejemplo, esperado};

    const COSTOS: Costos = Costos {
        administrativos: 300_000,
        publicidad: 500_000,
    };

    #[test]
    fn la_utilidad_descuenta_las_devoluciones_y_los_costos() {
        let p = ejemplo();
        let proyeccion = Proyeccion::de(&p, esperado(50.0, 20.0)).unwrap();
        let c = Caja::de(&p, COSTOS, Some(&proyeccion));
        // 50 entregados a 30.000 y 10 devueltos a 20.000 de flete.
        assert_eq!((c.ingreso, c.devoluciones_cobradas), (1_500_000, 200_000));
        assert_eq!(c.utilidad_recibida(), 500_000);
        assert_eq!(
            c.utilidad_proyectada(),
            Some(1_400_000),
            "más los 900.000 proyectados"
        );
        assert_eq!(c.sobre_la_inversion(c.utilidad_recibida()), Some(62.5));
        assert_eq!(c.sobre_la_inversion(1_400_000), Some(175.0));
        assert_eq!(c.sobre_la_inversion(-100_000), Some(-12.5));
    }

    #[test]
    fn sin_costos_no_hay_porcentaje_y_sin_proyeccion_no_hay_proyectada() {
        let mut p = ejemplo();
        p.grupos.get_mut("entregado").unwrap().con_ganancia = 47;
        let c = Caja::de(&p, Costos::default(), None);
        assert_eq!(c.utilidad_recibida(), 1_300_000);
        assert_eq!(c.utilidad_proyectada(), None);
        assert_eq!(c.sobre_la_inversion(1), None);
        assert_eq!(c.entregados_sin_ganancia, 3);
    }
}
