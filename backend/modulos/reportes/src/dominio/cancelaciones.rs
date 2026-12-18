//! REP-07 · Los motivos de cancelación: los pedidos que el equipo canceló en el periodo (el resultado que ganó ese
//! día, como en el desempeño: confirmado gana a cancelado), por motivo y por producto.
//!
//! - Cada pedido cuenta una vez por día: el total es el de los cancelados del equipo en el desempeño.
//! - Un pedido con dos productos cuenta en los dos (sin los retirados, que ya no tienen productos en los reportes).
//! - Un producto se reconoce por su ID en el origen: si cambió de nombre, se muestra el nombre con más pedidos.

use std::cmp::Reverse;
use std::collections::HashMap;

use nucleo::texto::normalizar;

/// Hasta cuántos productos lista el reporte (los de más cancelados).
pub(crate) const PRODUCTOS_CANCELADOS: usize = 200;

/// Un producto como llegó del origen.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ProductoDelOrigen {
    /// `None` si el origen no lo trae.
    pub(crate) id_externo: Option<i64>,
    pub(crate) nombre: String,
}

/// Los pedidos cancelados de un periodo con un motivo (`None`: sin motivo): todos (`producto` en `None`) o los que
/// llevaban un producto.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct FilaDeCancelados {
    pub(crate) producto: Option<ProductoDelOrigen>,
    pub(crate) motivo: Option<String>,
    pub(crate) pedidos: u32,
}

/// DIN-06 · El valor de los cancelados de un motivo (`None`: sin motivo) en una moneda: la suma de sus totales, sin
/// los retirados (ya no tienen valor en los reportes; sí cuentan en los motivos).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ValorDeMotivo {
    pub(crate) motivo: Option<String>,
    pub(crate) moneda: String,
    pub(crate) valor: i64,
}

/// Cuántos pedidos cancelados con un motivo (`None`: sin motivo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MotivoContado {
    pub(crate) motivo: Option<String>,
    pub(crate) pedidos: u32,
}

/// Los pedidos cancelados que llevaban un producto, en total y por motivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProductoCancelado {
    pub(crate) id_externo: Option<i64>,
    pub(crate) nombre: String,
    pub(crate) pedidos: u32,
    pub(crate) motivos: Vec<MotivoContado>,
}

/// REP-07 · Los cancelados del periodo por motivo y por producto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ResumenDeCancelados {
    pub(crate) cancelados: u32,
    /// Los de más pedidos primero; «sin motivo», al final.
    pub(crate) motivos: Vec<MotivoContado>,
    /// Los de más cancelados primero, hasta [`PRODUCTOS_CANCELADOS`].
    pub(crate) productos: Vec<ProductoCancelado>,
    /// Los productos que no caben en la lista.
    pub(crate) otros_productos: u32,
}

/// Cómo se reconoce un producto: por su ID en el origen o, sin él, por su nombre.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Clave {
    Id(i64),
    Nombre(String),
}

#[derive(Debug, Default)]
struct Acumulado {
    pedidos: u32,
    motivos: HashMap<Option<String>, u32>,
    nombres: HashMap<String, u32>,
}

/// Por pedidos de mayor a menor y por nombre; «sin motivo», al final.
fn ordenar(motivos: HashMap<Option<String>, u32>) -> Vec<MotivoContado> {
    let mut lista: Vec<MotivoContado> = motivos
        .into_iter()
        .filter(|(_, pedidos)| *pedidos > 0)
        .map(|(motivo, pedidos)| MotivoContado { motivo, pedidos })
        .collect();
    lista.sort_by_cached_key(|m| {
        (
            m.motivo.is_none(),
            Reverse(m.pedidos),
            m.motivo.as_deref().map(normalizar),
        )
    });
    lista
}

impl ResumenDeCancelados {
    pub(crate) fn de(filas: impl IntoIterator<Item = FilaDeCancelados>) -> Self {
        let mut motivos: HashMap<Option<String>, u32> = HashMap::new();
        let mut productos: HashMap<Clave, Acumulado> = HashMap::new();
        for fila in filas {
            match fila.producto {
                None => *motivos.entry(fila.motivo).or_default() += fila.pedidos,
                Some(producto) => {
                    let clave = match producto.id_externo {
                        Some(id) => Clave::Id(id),
                        None => Clave::Nombre(producto.nombre.clone()),
                    };
                    let a = productos.entry(clave).or_default();
                    a.pedidos += fila.pedidos;
                    *a.motivos.entry(fila.motivo).or_default() += fila.pedidos;
                    *a.nombres.entry(producto.nombre).or_default() += fila.pedidos;
                }
            }
        }
        let mut productos: Vec<ProductoCancelado> = productos
            .into_iter()
            .map(|(clave, a)| {
                let nombre = a
                    .nombres
                    .into_iter()
                    .min_by(|(n1, p1), (n2, p2)| p2.cmp(p1).then_with(|| n1.cmp(n2)))
                    .map(|(n, _)| n)
                    .unwrap_or_default();
                ProductoCancelado {
                    id_externo: match clave {
                        Clave::Id(id) => Some(id),
                        Clave::Nombre(_) => None,
                    },
                    nombre,
                    pedidos: a.pedidos,
                    motivos: ordenar(a.motivos),
                }
            })
            .collect();
        productos.sort_by_cached_key(|p| (Reverse(p.pedidos), normalizar(&p.nombre), p.id_externo));
        let otros = productos.len().saturating_sub(PRODUCTOS_CANCELADOS);
        productos.truncate(PRODUCTOS_CANCELADOS);
        let motivos = ordenar(motivos);
        Self {
            cancelados: motivos.iter().map(|m| m.pedidos).sum(),
            motivos,
            productos,
            otros_productos: u32::try_from(otros).unwrap_or(u32::MAX),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn fila(producto: Option<(Option<i64>, &str)>, motivo: Option<&str>, pedidos: u32) -> FilaDeCancelados {
        FilaDeCancelados {
            producto: producto.map(|(id_externo, nombre)| ProductoDelOrigen {
                id_externo,
                nombre: nombre.to_owned(),
            }),
            motivo: motivo.map(str::to_owned),
            pedidos,
        }
    }

    fn contado(motivo: Option<&str>, pedidos: u32) -> MotivoContado {
        MotivoContado {
            motivo: motivo.map(str::to_owned),
            pedidos,
        }
    }

    #[test]
    fn los_motivos_van_de_mas_a_menos_y_sin_motivo_al_final() {
        let r = ResumenDeCancelados::de([
            fila(None, None, 9),
            fila(None, Some("No contesta"), 2),
            fila(None, Some("Ya no lo quiere"), 5),
            fila(None, Some("Datos errados"), 2),
            // Los totales de lo borrado se suman a lo de las vistas.
            fila(None, Some("Ya no lo quiere"), 1),
        ]);
        assert_eq!(r.cancelados, 19);
        assert_eq!(
            r.motivos,
            [
                contado(Some("Ya no lo quiere"), 6),
                contado(Some("Datos errados"), 2),
                contado(Some("No contesta"), 2),
                contado(None, 9),
            ]
        );
        assert!(r.productos.is_empty());
        assert_eq!(ResumenDeCancelados::de([]), ResumenDeCancelados::default());
    }

    #[test]
    fn un_producto_se_reconoce_por_su_id_aunque_cambie_de_nombre() {
        let r = ResumenDeCancelados::de([
            fila(Some((Some(55), "CREMA FACIAL")), Some("Ya no lo quiere"), 3),
            fila(Some((Some(55), "Crema facial 50 ml")), Some("Ya no lo quiere"), 1),
            fila(Some((Some(55), "Crema facial 50 ml")), None, 1),
            fila(Some((None, "Regalo")), Some("No contesta"), 2),
            fila(Some((None, "Otro regalo")), Some("No contesta"), 2),
        ]);
        assert_eq!(r.productos.len(), 3);
        let crema = &r.productos[0];
        assert_eq!(
            (crema.id_externo, crema.nombre.as_str(), crema.pedidos),
            (Some(55), "CREMA FACIAL", 5)
        );
        assert_eq!(
            crema.motivos,
            [contado(Some("Ya no lo quiere"), 4), contado(None, 1)]
        );
        let nombres: Vec<&str> = r.productos.iter().map(|p| p.nombre.as_str()).collect();
        assert_eq!(
            nombres,
            ["CREMA FACIAL", "Otro regalo", "Regalo"],
            "empates por nombre"
        );
        assert_eq!(r.cancelados, 0, "el total sale de las filas sin producto");
    }

    #[test]
    fn la_lista_de_productos_tiene_un_tope() {
        let filas = (0..PRODUCTOS_CANCELADOS + 5).map(|i| {
            let id = i64::try_from(i).unwrap();
            fila(Some((Some(id), "P")), None, 1)
        });
        let r = ResumenDeCancelados::de(filas);
        assert_eq!(r.productos.len(), PRODUCTOS_CANCELADOS);
        assert_eq!(r.otros_productos, 5);
    }
}
