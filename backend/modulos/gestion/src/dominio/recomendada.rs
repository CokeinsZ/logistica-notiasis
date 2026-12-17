//! ENV-12 · La transportadora recomendada para un pedido, en su ficha: la que la empresa recomienda en la ciudad del
//! cliente (`envios`) o, si los productos del pedido van con otra allí, la de esos productos.

use std::collections::{HashMap, HashSet};

use super::Pedido;

/// Una transportadora del catálogo, por su id y su nombre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TransportadoraRecomendada {
    pub(crate) id: i16,
    pub(crate) nombre: String,
}

/// Una transportadora como la recomienda la empresa: con su alterna y su nota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recomendada {
    pub(crate) transportadora: TransportadoraRecomendada,
    pub(crate) alterna: Option<TransportadoraRecomendada>,
    pub(crate) nota: Option<String>,
}

impl Recomendada {
    /// Si la transportadora reconocida de un pedido es esta o su alterna.
    fn incluye(&self, transportadora: Option<i16>) -> bool {
        transportadora.is_some_and(|id| {
            self.transportadora.id == id || self.alterna.as_ref().is_some_and(|a| a.id == id)
        })
    }
}

/// Lo que la empresa recomienda en la ciudad de un pedido: la de la ciudad y la de los productos del pedido que van
/// con otra allí (juntos los que van igual).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecomendacionDeLaCiudad {
    /// Como la escribió la empresa.
    pub(crate) ciudad: String,
    pub(crate) de_la_ciudad: Recomendada,
    /// Los productos del pedido (IDs del catálogo) y la suya.
    pub(crate) por_producto: Vec<(Vec<i64>, Recomendada)>,
}

/// La recomendación como se muestra en la ficha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecomendacionDelPedido {
    pub(crate) ciudad: String,
    /// Una línea por transportadora: primero la de los productos que van con otra, con sus nombres; al final, la de
    /// la ciudad (`None`) si algo del pedido va con ella.
    pub(crate) lineas: Vec<(Option<Vec<String>>, Recomendada)>,
    /// Todo el pedido va con una transportadora y la que tiene en Dropi no es esa ni su alterna.
    pub(crate) otra_en_dropi: bool,
}

impl RecomendacionDelPedido {
    /// `nombres`: el de cada producto del catálogo del pedido.
    pub(crate) fn de(r: RecomendacionDeLaCiudad, pedido: &Pedido, nombres: &HashMap<i64, String>) -> Self {
        let con_otra: HashSet<i64> = r
            .por_producto
            .iter()
            .flat_map(|(ids, _)| ids.iter().copied())
            .collect();
        // Las líneas sin producto del catálogo, o con uno que no va con otra, van con la de la ciudad.
        let algo_con_la_ciudad = pedido.lineas.is_empty()
            || pedido
                .lineas
                .iter()
                .any(|l| l.producto.is_none_or(|p| !con_otra.contains(&p)));
        let mut lineas: Vec<(Option<Vec<String>>, Recomendada)> = r
            .por_producto
            .into_iter()
            .map(|(ids, recomendada)| {
                let productos = ids
                    .iter()
                    .map(|id| {
                        nombres
                            .get(id)
                            .cloned()
                            .unwrap_or_else(|| format!("Producto {id}"))
                    })
                    .collect();
                (Some(productos), recomendada)
            })
            .collect();
        if algo_con_la_ciudad {
            lineas.push((None, r.de_la_ciudad));
        }
        let otra_en_dropi = match lineas.as_slice() {
            [(_, unica)] => {
                !pedido.transportadora.trim().is_empty() && !unica.incluye(pedido.transportadora_id)
            }
            _ => false,
        };
        Self {
            ciudad: r.ciudad,
            lineas,
            otra_en_dropi,
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use jiff::civil::date;

    use crate::dominio::Linea;
    use crate::dominio::pedido::pruebas::pedido;

    fn transportadora(id: i16, nombre: &str) -> TransportadoraRecomendada {
        TransportadoraRecomendada {
            id,
            nombre: nombre.into(),
        }
    }

    fn recomendada(id: i16, nombre: &str) -> Recomendada {
        Recomendada {
            transportadora: transportadora(id, nombre),
            alterna: None,
            nota: None,
        }
    }

    /// Medellín: TCC (o Envía) para todos, menos la crema (101), que va con Coordinadora.
    fn medellin(por_producto: Vec<(Vec<i64>, Recomendada)>) -> RecomendacionDeLaCiudad {
        RecomendacionDeLaCiudad {
            ciudad: "Medellín".into(),
            de_la_ciudad: Recomendada {
                alterna: Some(transportadora(3, "Envía")),
                nota: Some("Bodega en Itagüí".into()),
                ..recomendada(2, "TCC")
            },
            por_producto,
        }
    }

    fn con_lineas(productos: &[Option<i64>], transportadora: &str, id: Option<i16>) -> Pedido {
        Pedido {
            transportadora: transportadora.into(),
            transportadora_id: id,
            lineas: productos
                .iter()
                .map(|p| Linea {
                    producto: *p,
                    nombre: "Producto de Dropi".into(),
                    cantidad: 1,
                })
                .collect(),
            ..pedido(1, date(2026, 12, 17))
        }
    }

    fn nombres() -> HashMap<i64, String> {
        HashMap::from([(101, "Crema facial".to_owned()), (102, "Reloj".to_owned())])
    }

    fn resumen(r: &RecomendacionDelPedido) -> Vec<(Option<Vec<String>>, &str)> {
        r.lineas
            .iter()
            .map(|(productos, rec)| (productos.clone(), rec.transportadora.nombre.as_str()))
            .collect()
    }

    #[test]
    fn sin_productos_con_otra_va_la_de_la_ciudad_y_su_alterna_tambien_sirve() {
        let r = RecomendacionDelPedido::de(
            medellin(Vec::new()),
            &con_lineas(&[Some(102)], "ENVIA", Some(3)),
            &nombres(),
        );
        assert_eq!(resumen(&r), [(None, "TCC")]);
        assert!(!r.otra_en_dropi, "Envía es la alterna");

        let r = RecomendacionDelPedido::de(
            medellin(Vec::new()),
            &con_lineas(&[Some(102)], "INTERRAPIDISIMO", Some(4)),
            &nombres(),
        );
        assert!(r.otra_en_dropi);
        // Una transportadora que no está en el catálogo tampoco es la recomendada; sin ninguna, no se compara.
        let r = RecomendacionDelPedido::de(
            medellin(Vec::new()),
            &con_lineas(&[Some(102)], "SERVIENTREGA", None),
            &nombres(),
        );
        assert!(r.otra_en_dropi);
        let r = RecomendacionDelPedido::de(medellin(Vec::new()), &con_lineas(&[None], " ", None), &nombres());
        assert!(!r.otra_en_dropi);
    }

    #[test]
    fn si_todo_el_pedido_va_con_otra_solo_sale_esa() {
        let r = RecomendacionDelPedido::de(
            medellin(vec![(vec![101], recomendada(1, "Coordinadora"))]),
            &con_lineas(&[Some(101), Some(101)], "TCC", Some(2)),
            &nombres(),
        );
        assert_eq!(
            resumen(&r),
            [(Some(vec!["Crema facial".to_owned()]), "Coordinadora")]
        );
        assert!(r.otra_en_dropi, "en Dropi va con TCC, la de la ciudad");
    }

    #[test]
    fn con_productos_que_van_distinto_salen_las_dos_y_no_se_compara() {
        let r = RecomendacionDelPedido::de(
            medellin(vec![(vec![101], recomendada(1, "Coordinadora"))]),
            &con_lineas(&[Some(101), None], "INTERRAPIDISIMO", Some(4)),
            &nombres(),
        );
        assert_eq!(
            resumen(&r),
            [
                (Some(vec!["Crema facial".to_owned()]), "Coordinadora"),
                (None, "TCC")
            ]
        );
        assert!(!r.otra_en_dropi);
        assert_eq!(r.ciudad, "Medellín");
    }
}
