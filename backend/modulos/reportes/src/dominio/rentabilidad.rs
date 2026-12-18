//! DIN-07 (fase 11) · La rentabilidad por producto: de los pedidos creados en el periodo que llevaban cada producto, en
//! cada moneda (nunca se mezclan), cuántos se confirmaron, entregaron y devolvieron, y lo que dejaron:
//!
//! - **Ventas**: el valor de los entregados. **Costo** y **fletes**: los de los entregados.
//! - **Devoluciones cobradas**: los fletes de los devueltos (Dropi los cobra a la tienda).
//! - **Ganancia neta**: la ganancia de los entregados (la exacta o, sin ella, la estimada) menos las devoluciones
//!   cobradas. Lo que sigue en curso todavía no deja nada.
//!
//! Un pedido con varios productos reparte su dinero entre ellos según el costo de cada línea (o, si a alguna le falta
//! el costo, según las unidades); eso lo hace la consulta. Un producto se reconoce por su ID en el origen: si cambió de
//! nombre, sale el nombre con más pedidos (como en los motivos de cancelación). La lista trae los de más pedidos.

use std::cmp::Reverse;
use std::collections::HashMap;

use nucleo::texto::normalizar;

use super::cancelaciones::ProductoDelOrigen;
use super::dinero::{EN_CURSO, Sumas, avanzo};

/// Hasta cuántos productos trae la lista (los de más pedidos).
pub(crate) const PRODUCTOS_RENTABILIDAD: usize = 100;

/// Los pedidos de un producto en un grupo y una moneda, con su parte del dinero de cada pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FilaDeRentabilidad {
    pub(crate) producto: ProductoDelOrigen,
    pub(crate) moneda: String,
    pub(crate) grupo: String,
    pub(crate) sumas: Sumas,
}

/// Lo que dejó un producto en una moneda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RentabilidadDeProducto {
    pub(crate) id_externo: Option<i64>,
    pub(crate) nombre: String,
    pub(crate) moneda: String,
    pub(crate) pedidos: u32,
    pub(crate) confirmados: u32,
    pub(crate) entregados: u32,
    pub(crate) devueltos: u32,
    pub(crate) en_curso: u32,
    pub(crate) ventas: i64,
    /// `None` si ningún entregado tiene el costo.
    pub(crate) costo: Option<i64>,
    pub(crate) fletes: i64,
    pub(crate) devoluciones_cobradas: i64,
    /// `None` si no hay entregados con ganancia ni devueltos.
    pub(crate) ganancia_neta: Option<i64>,
    /// Entregados sin ganancia (les falta el costo): la ganancia neta no los cuenta.
    pub(crate) entregados_sin_ganancia: u32,
    /// Entregados con la ganancia exacta de Dropi.
    pub(crate) exactas: u32,
}

/// DIN-07 · La rentabilidad de los productos del periodo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Rentabilidad {
    /// Los de más pedidos primero, hasta [`PRODUCTOS_RENTABILIDAD`].
    pub(crate) productos: Vec<RentabilidadDeProducto>,
    /// Los que no caben en la lista.
    pub(crate) otros_productos: u32,
}

/// Cómo se reconoce un producto en una moneda: por su ID en el origen o, sin él, por su nombre.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Clave {
    Id(String, i64),
    Nombre(String, String),
}

#[derive(Debug, Default)]
struct Acumulado {
    grupos: HashMap<String, Sumas>,
    nombres: HashMap<String, u32>,
}

impl Rentabilidad {
    pub(crate) fn de(filas: impl IntoIterator<Item = FilaDeRentabilidad>) -> Self {
        let mut productos: HashMap<Clave, Acumulado> = HashMap::new();
        for f in filas {
            let clave = match f.producto.id_externo {
                Some(id) => Clave::Id(f.moneda.clone(), id),
                None => Clave::Nombre(f.moneda.clone(), f.producto.nombre.clone()),
            };
            let a = productos.entry(clave).or_default();
            *a.grupos.entry(f.grupo).or_default() += f.sumas;
            *a.nombres.entry(f.producto.nombre).or_default() += f.sumas.pedidos;
        }
        let mut lista: Vec<RentabilidadDeProducto> = productos
            .into_iter()
            .map(|(clave, a)| {
                let nombre = a
                    .nombres
                    .into_iter()
                    .min_by(|(n1, p1), (n2, p2)| p2.cmp(p1).then_with(|| n1.cmp(n2)))
                    .map(|(n, _)| n)
                    .unwrap_or_default();
                let (moneda, id_externo) = match clave {
                    Clave::Id(moneda, id) => (moneda, Some(id)),
                    Clave::Nombre(moneda, _) => (moneda, None),
                };
                let de = |incluir: &dyn Fn(&str) -> bool| {
                    let mut s = Sumas::default();
                    for (grupo, sumas) in &a.grupos {
                        if incluir(grupo) {
                            s += *sumas;
                        }
                    }
                    s
                };
                let todos = de(&|_| true);
                let confirmados = de(&|g| avanzo(g));
                let entregados = de(&|g| g == "entregado");
                let devueltos = de(&|g| g == "devolucion");
                let en_curso = de(&|g| EN_CURSO.contains(&g));
                let devoluciones_cobradas = devueltos.flete;
                let ganancia_neta = (entregados.con_ganancia > 0 || devueltos.pedidos > 0)
                    .then_some(entregados.ganancia - devoluciones_cobradas);
                RentabilidadDeProducto {
                    id_externo,
                    nombre,
                    moneda,
                    pedidos: todos.pedidos,
                    confirmados: confirmados.pedidos,
                    entregados: entregados.pedidos,
                    devueltos: devueltos.pedidos,
                    en_curso: en_curso.pedidos,
                    ventas: entregados.valor,
                    costo: (entregados.con_costo > 0).then_some(entregados.costo),
                    fletes: entregados.flete,
                    devoluciones_cobradas,
                    ganancia_neta,
                    entregados_sin_ganancia: entregados.pedidos.saturating_sub(entregados.con_ganancia),
                    exactas: entregados.exactas,
                }
            })
            .collect();
        lista.sort_by_cached_key(|p| {
            (
                Reverse(p.pedidos),
                normalizar(&p.nombre),
                p.id_externo,
                p.moneda.clone(),
            )
        });
        let otros = lista.len().saturating_sub(PRODUCTOS_RENTABILIDAD);
        lista.truncate(PRODUCTOS_RENTABILIDAD);
        Self {
            productos: lista,
            otros_productos: u32::try_from(otros).unwrap_or(u32::MAX),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn fila(
        id: Option<i64>,
        nombre: &str,
        grupo: &str,
        pedidos: u32,
        valor: i64,
        flete: i64,
        ganancia: Option<i64>,
    ) -> FilaDeRentabilidad {
        FilaDeRentabilidad {
            producto: ProductoDelOrigen {
                id_externo: id,
                nombre: nombre.into(),
            },
            moneda: "COP".into(),
            grupo: grupo.into(),
            sumas: Sumas {
                pedidos,
                valor,
                flete,
                con_flete: pedidos,
                costo: ganancia.map_or(0, |g| valor - flete - g),
                con_costo: if ganancia.is_some() { pedidos } else { 0 },
                ganancia: ganancia.unwrap_or(0),
                con_ganancia: if ganancia.is_some() { pedidos } else { 0 },
                exactas: 0,
            },
        }
    }

    #[test]
    fn la_ganancia_neta_es_la_de_los_entregados_menos_las_devoluciones_cobradas() {
        let r = Rentabilidad::de([
            fila(Some(1), "Crema", "entregado", 3, 300_000, 60_000, Some(120_000)),
            fila(Some(1), "Crema", "devolucion", 1, 100_000, 20_000, Some(40_000)),
            fila(Some(1), "Crema", "en_camino", 2, 200_000, 40_000, Some(80_000)),
            fila(Some(1), "Crema", "cancelado", 1, 100_000, 20_000, None),
            // El mismo producto con otro nombre: se suma y sale el nombre con más pedidos.
            fila(
                Some(1),
                "Crema vieja",
                "pendiente_confirmacion",
                1,
                100_000,
                20_000,
                None,
            ),
        ]);
        assert_eq!(r.productos.len(), 1);
        let p = &r.productos[0];
        assert_eq!(p.nombre, "Crema");
        assert_eq!(
            (p.pedidos, p.confirmados, p.entregados, p.devueltos, p.en_curso),
            (8, 6, 3, 1, 2)
        );
        assert_eq!((p.ventas, p.costo, p.fletes), (300_000, Some(120_000), 60_000));
        assert_eq!(p.devoluciones_cobradas, 20_000);
        assert_eq!(p.ganancia_neta, Some(100_000), "120.000 − 20.000");
        assert_eq!(p.entregados_sin_ganancia, 0);
    }

    #[test]
    fn van_los_de_mas_pedidos_cada_moneda_aparte_y_sin_ganancia_si_no_hay_de_donde() {
        let mut quetzales = fila(Some(1), "Crema", "entregado", 1, 229, 36, Some(100));
        quetzales.moneda = "GTQ".into();
        let r = Rentabilidad::de([
            fila(Some(1), "Crema", "entregado", 2, 200_000, 40_000, None),
            fila(
                Some(2),
                "Serum",
                "pendiente_confirmacion",
                5,
                500_000,
                100_000,
                None,
            ),
            fila(None, "Sin ID", "en_camino", 1, 50_000, 10_000, Some(20_000)),
            quetzales,
        ]);
        let orden: Vec<(&str, &str, u32)> = r
            .productos
            .iter()
            .map(|p| (p.nombre.as_str(), p.moneda.as_str(), p.pedidos))
            .collect();
        assert_eq!(
            orden,
            [
                ("Serum", "COP", 5),
                ("Crema", "COP", 2),
                ("Crema", "GTQ", 1),
                ("Sin ID", "COP", 1)
            ]
        );
        let crema = &r.productos[1];
        assert_eq!(
            (crema.costo, crema.ganancia_neta, crema.entregados_sin_ganancia),
            (None, None, 2)
        );
        assert_eq!(
            r.productos[0].ganancia_neta, None,
            "solo pendientes: nada todavía"
        );
        assert_eq!(r.otros_productos, 0);
    }

    #[test]
    fn la_lista_tiene_un_tope() {
        let filas: Vec<_> = (0..105)
            .map(|i| {
                fila(
                    Some(i),
                    &format!("P{i:03}"),
                    "entregado",
                    1,
                    1_000,
                    100,
                    Some(500),
                )
            })
            .collect();
        let r = Rentabilidad::de(filas);
        assert_eq!(r.productos.len(), PRODUCTOS_RENTABILIDAD);
        assert_eq!(r.otros_productos, 5);
    }
}
