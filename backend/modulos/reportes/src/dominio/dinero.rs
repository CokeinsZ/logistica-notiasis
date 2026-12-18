//! DIN-04 y DIN-05 (fase 11) · El dinero de los pedidos en el tablero, siempre por moneda (nunca se mezclan, ADR 0014) y
//! en la unidad menor:
//!
//! - **Valor** de un grupo: la suma de los totales de sus pedidos.
//! - **Promedios del periodo** (DIN-04), de los confirmados (lo que avanzó: ni pendiente ni cancelado): ticket (total),
//!   flete, costo del producto y ganancia por pedido. Cada uno, de los pedidos que lo tienen: el costo falta si a una
//!   línea le falta; la ganancia es la exacta que mandó Dropi o, mientras no llega, la estimada (total − costo − flete).
//! - **Ahora mismo** (DIN-05): de los pendientes, su valor y lo que dejarían si se entregan; de los que siguen en curso
//!   (por despachar, en camino, en oficina o en novedad), su valor, los fletes que se pagarían si se devuelven y la
//!   ganancia que dejarían si se entregan.
//!
//! Los promedios se redondean al entero más cercano (la mitad hacia arriba).

use std::collections::BTreeMap;
use std::ops::AddAssign;

use super::PorGrupo;

/// Si un grupo cuenta como confirmado: lo que avanzó, como [`PorGrupo::confirmados`].
pub(crate) fn avanzo(grupo: &str) -> bool {
    !matches!(grupo, "pendiente_confirmacion" | "cancelado")
}

/// Los grupos de lo que sigue en curso con la transportadora (o por despachar).
pub(crate) const EN_CURSO: [&str; 4] = ["por_despachar", "en_camino", "en_oficina", "novedad"];

/// Las sumas de dinero de unos pedidos: cuántos, su valor y, de los que lo tienen, su flete, su costo y su ganancia.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Sumas {
    pub(crate) pedidos: u32,
    /// La suma de los totales.
    pub(crate) valor: i64,
    pub(crate) flete: i64,
    /// Cuántos tienen el flete (todos, salvo lo borrado antes del 18/12/2026).
    pub(crate) con_flete: u32,
    pub(crate) costo: i64,
    pub(crate) con_costo: u32,
    /// La exacta o, sin ella, la estimada.
    pub(crate) ganancia: i64,
    pub(crate) con_ganancia: u32,
    /// Cuántos tienen la ganancia exacta de Dropi.
    pub(crate) exactas: u32,
}

impl AddAssign for Sumas {
    fn add_assign(&mut self, o: Self) {
        self.pedidos += o.pedidos;
        self.valor += o.valor;
        self.flete += o.flete;
        self.con_flete += o.con_flete;
        self.costo += o.costo;
        self.con_costo += o.con_costo;
        self.ganancia += o.ganancia;
        self.con_ganancia += o.con_ganancia;
        self.exactas += o.exactas;
    }
}

/// El promedio redondeado al entero más cercano (la mitad hacia arriba). `None` sin pedidos.
pub(crate) fn promedio(suma: i64, n: u32) -> Option<i64> {
    if n == 0 {
        return None;
    }
    let n = i128::from(n);
    let redondeado = (2 * i128::from(suma) + n).div_euclid(2 * n);
    i64::try_from(redondeado).ok()
}

impl Sumas {
    pub(crate) fn ticket_promedio(&self) -> Option<i64> {
        promedio(self.valor, self.pedidos)
    }

    pub(crate) fn flete_promedio(&self) -> Option<i64> {
        promedio(self.flete, self.con_flete)
    }

    pub(crate) fn costo_promedio(&self) -> Option<i64> {
        promedio(self.costo, self.con_costo)
    }

    pub(crate) fn ganancia_promedio(&self) -> Option<i64> {
        promedio(self.ganancia, self.con_ganancia)
    }

    /// La ganancia, si algún pedido la tiene.
    pub(crate) fn ganancia(&self) -> Option<i64> {
        (self.con_ganancia > 0).then_some(self.ganancia)
    }

    /// Los fletes, si algún pedido los tiene.
    pub(crate) fn fletes(&self) -> Option<i64> {
        (self.con_flete > 0).then_some(self.flete)
    }
}

/// Los pedidos de una moneda, por grupo (solo los grupos que tienen pedidos), con sus sumas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PedidosDeMoneda {
    pub(crate) moneda: String,
    /// Por la clave del grupo (`entregado`, `en_camino`…).
    pub(crate) grupos: BTreeMap<String, Sumas>,
}

impl PedidosDeMoneda {
    /// Cuántos pedidos hay en cada grupo. `None` si algún grupo no se conoce.
    pub(crate) fn conteos(&self) -> Option<PorGrupo> {
        let mut g = PorGrupo::default();
        for (grupo, s) in &self.grupos {
            if !g.sumar(grupo, s.pedidos) {
                return None;
            }
        }
        Some(g)
    }

    /// Las sumas de los grupos que cumplen `incluir`.
    pub(crate) fn de(&self, incluir: impl Fn(&str) -> bool) -> Sumas {
        let mut total = Sumas::default();
        for (grupo, s) in &self.grupos {
            if incluir(grupo) {
                total += *s;
            }
        }
        total
    }

    /// Las de un grupo.
    pub(crate) fn del_grupo(&self, grupo: &str) -> Sumas {
        self.grupos.get(grupo).copied().unwrap_or_default()
    }

    /// Las de los confirmados (lo que avanzó).
    pub(crate) fn confirmados(&self) -> Sumas {
        self.de(avanzo)
    }

    /// Las de todos.
    pub(crate) fn todos(&self) -> Sumas {
        self.de(|_| true)
    }

    /// DIN-05 · Las de lo que sigue en curso.
    pub(crate) fn en_curso(&self) -> Sumas {
        self.de(|g| EN_CURSO.contains(&g))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn sumas(
        pedidos: u32,
        valor: i64,
        flete: i64,
        costo: Option<i64>,
        ganancia: Option<(i64, bool)>,
    ) -> Sumas {
        Sumas {
            pedidos,
            valor,
            flete,
            con_flete: pedidos,
            costo: costo.unwrap_or(0),
            con_costo: if costo.is_some() { pedidos } else { 0 },
            ganancia: ganancia.map_or(0, |(g, _)| g),
            con_ganancia: if ganancia.is_some() { pedidos } else { 0 },
            exactas: if ganancia.is_some_and(|(_, exacta)| exacta) {
                pedidos
            } else {
                0
            },
        }
    }

    fn ejemplo() -> PedidosDeMoneda {
        let mut grupos = BTreeMap::new();
        grupos.insert(
            "pendiente_confirmacion".into(),
            sumas(2, 200_000, 40_000, Some(80_000), Some((80_000, false))),
        );
        grupos.insert(
            "cancelado".into(),
            sumas(1, 90_000, 20_000, Some(36_000), Some((34_000, false))),
        );
        grupos.insert(
            "en_camino".into(),
            sumas(2, 220_000, 44_000, Some(88_000), Some((88_000, false))),
        );
        grupos.insert(
            "entregado".into(),
            sumas(3, 330_000, 66_000, Some(132_000), Some((120_000, true))),
        );
        // Un devuelto sin costo (una línea sin costo): no entra en el costo ni en la ganancia.
        grupos.insert("devolucion".into(), sumas(1, 100_000, 25_000, None, None));
        PedidosDeMoneda {
            moneda: "COP".into(),
            grupos,
        }
    }

    #[test]
    fn los_promedios_son_de_los_confirmados_que_tienen_cada_dato() {
        let p = ejemplo();
        let c = p.confirmados();
        assert_eq!((c.pedidos, c.valor), (6, 650_000));
        // 650.000 ÷ 6 = 108.333,3; 135.000 ÷ 6 = 22.500; 220.000 ÷ 5 = 44.000; 208.000 ÷ 5 = 41.600.
        assert_eq!(c.ticket_promedio(), Some(108_333));
        assert_eq!(c.flete_promedio(), Some(22_500));
        assert_eq!(c.costo_promedio(), Some(44_000));
        assert_eq!(c.ganancia_promedio(), Some(41_600));
        assert_eq!((c.con_ganancia, c.exactas), (5, 3));
        assert_eq!(p.todos().valor, 940_000);
        let g = p.conteos().unwrap();
        assert_eq!((g.total(), g.confirmados()), (9, 6));
    }

    #[test]
    fn ahora_mismo_separa_pendientes_y_lo_que_sigue_en_curso() {
        let p = ejemplo();
        let pendientes = p.del_grupo("pendiente_confirmacion");
        assert_eq!((pendientes.valor, pendientes.ganancia()), (200_000, Some(80_000)));
        let en_curso = p.en_curso();
        assert_eq!((en_curso.pedidos, en_curso.valor), (2, 220_000));
        assert_eq!(
            (en_curso.fletes(), en_curso.ganancia()),
            (Some(44_000), Some(88_000))
        );
        assert_eq!(p.del_grupo("novedad"), Sumas::default());
        assert_eq!(
            Sumas::default().ganancia(),
            None,
            "sin pedidos con ganancia, no hay ganancia"
        );
    }

    #[test]
    fn un_grupo_desconocido_no_da_conteos() {
        let mut p = ejemplo();
        p.grupos.insert("otro".into(), Sumas::default());
        assert_eq!(p.conteos(), None);
    }

    #[test]
    fn los_promedios_redondean_la_mitad_hacia_arriba() {
        assert_eq!(promedio(5, 2), Some(3));
        assert_eq!(promedio(-5, 2), Some(-2));
        assert_eq!(promedio(100_001, 3), Some(33_334));
        assert_eq!(promedio(7, 0), None);
    }
}
