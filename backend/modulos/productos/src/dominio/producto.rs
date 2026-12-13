//! Producto de una empresa (PRO-01 a PRO-03): el nombre exacto como sale en Dropi, sus IDs de Dropi,
//! especificaciones para la confirmadora, su proveedor y el precio por cantidad (x1, x2, x3…). Con
//! los IDs o el nombre se reconocen los productos de los pedidos (fase 4) y con los precios se revisa
//! el valor de cada pedido (fase 5). No se borran: se desactivan.

use std::collections::BTreeSet;

use nucleo::{ErrorDeCampo, texto};

/// El precio de vender `cantidad` unidades juntas, en la unidad menor de la moneda del país del producto
/// (pesos en Colombia, centavos de quetzal en Guatemala), como los totales de los pedidos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PrecioPorCantidad {
    pub(crate) cantidad: i16,
    pub(crate) precio: i64,
}

/// Hasta cuántas unidades se le pone precio (la base lo exige).
pub(crate) const CANTIDAD_MAXIMA: i16 = 20;
/// IDs de Dropi de un producto (las variantes del mismo producto en Dropi).
pub(crate) const MAXIMO_IDS: usize = 50;

/// Lo que se escribe de un producto, ya validado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosProducto {
    pub(crate) nombre: String,
    /// El país de Dropi del producto (ADR 0014): sus precios van en esa moneda y sus IDs son de ese catálogo.
    pub(crate) pais: String,
    /// Sin repetir, en orden.
    pub(crate) ids_dropi: Vec<i64>,
    pub(crate) especificaciones: Option<String>,
    pub(crate) proveedor: Option<i64>,
    pub(crate) activo: bool,
    /// Uno por cantidad, de menor a mayor.
    pub(crate) precios: Vec<PrecioPorCantidad>,
}

impl DatosProducto {
    pub(crate) fn nuevos(
        nombre: &str,
        pais: &str,
        ids_dropi: &[i64],
        especificaciones: Option<&str>,
        proveedor: Option<i64>,
        activo: bool,
        precios: &[PrecioPorCantidad],
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        let nombre = texto::obligatorio(
            "nombre",
            nombre,
            2..=200,
            "Escribe el nombre exacto como sale en Dropi (de 2 a 200 caracteres).",
        )
        .map_err(|e| errores.push(e))
        .ok();
        let pais = pais_valido(pais).map_err(|e| errores.push(e)).ok();
        let ids_dropi = ids_validos(ids_dropi).map_err(|e| errores.push(e)).ok();
        let especificaciones = texto::parrafos(
            "especificaciones",
            especificaciones,
            5000,
            "Las especificaciones pueden tener hasta 5000 caracteres.",
        )
        .map_err(|e| errores.push(e))
        .ok();
        let precios = precios_validos(precios).map_err(|e| errores.push(e)).ok();
        match (nombre, pais, ids_dropi, especificaciones, precios) {
            (Some(nombre), Some(pais), Some(ids_dropi), Some(especificaciones), Some(precios))
                if errores.is_empty() =>
            {
                Ok(Self {
                    nombre,
                    pais,
                    ids_dropi,
                    especificaciones,
                    proveedor,
                    activo,
                    precios,
                })
            }
            _ => Err(errores),
        }
    }
}

/// Un código de país de dos letras (`CO`, `GT`…), en mayúsculas.
fn pais_valido(pais: &str) -> Result<String, ErrorDeCampo> {
    let pais = pais.trim().to_ascii_uppercase();
    if pais.len() == 2 && pais.bytes().all(|b| b.is_ascii_uppercase()) {
        Ok(pais)
    } else {
        Err(ErrorDeCampo::nuevo("pais", "Elige el país del producto."))
    }
}

fn ids_validos(ids: &[i64]) -> Result<Vec<i64>, ErrorDeCampo> {
    if ids.iter().any(|id| *id <= 0) {
        return Err(ErrorDeCampo::nuevo(
            "ids_dropi",
            "Los IDs de Dropi son números mayores que cero.",
        ));
    }
    let sin_repetir: BTreeSet<i64> = ids.iter().copied().collect();
    if sin_repetir.len() > MAXIMO_IDS {
        return Err(ErrorDeCampo::nuevo(
            "ids_dropi",
            format!("Un producto puede tener hasta {MAXIMO_IDS} IDs de Dropi."),
        ));
    }
    Ok(sin_repetir.into_iter().collect())
}

fn precios_validos(precios: &[PrecioPorCantidad]) -> Result<Vec<PrecioPorCantidad>, ErrorDeCampo> {
    let error = |mensaje: String| Err(ErrorDeCampo::nuevo("precios", mensaje));
    if precios
        .iter()
        .any(|p| !(1..=CANTIDAD_MAXIMA).contains(&p.cantidad))
    {
        return error(format!("La cantidad va de 1 a {CANTIDAD_MAXIMA}."));
    }
    if precios.iter().any(|p| p.precio <= 0) {
        return error("Cada precio es mayor que cero.".into());
    }
    let cantidades: BTreeSet<i16> = precios.iter().map(|p| p.cantidad).collect();
    if cantidades.len() < precios.len() {
        return error("Cada cantidad lleva un solo precio.".into());
    }
    let mut ordenados = precios.to_vec();
    ordenados.sort();
    Ok(ordenados)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn precio(cantidad: i16, precio: i64) -> PrecioPorCantidad {
        PrecioPorCantidad { cantidad, precio }
    }

    #[test]
    fn un_producto_valido_queda_limpio_y_ordenado() {
        let datos = DatosProducto::nuevos(
            "  Cayenne   Pro x2 ",
            " gt",
            &[67890, 12345, 67890],
            Some("Talla única.\n\nColor negro.   \n"),
            Some(4),
            true,
            &[precio(2, 99_000), precio(1, 59_900)],
        )
        .unwrap();
        assert_eq!(datos.nombre, "Cayenne Pro x2");
        assert_eq!(datos.pais, "GT");
        assert_eq!(datos.ids_dropi, [12345, 67890], "sin repetir y en orden");
        assert_eq!(
            datos.especificaciones.as_deref(),
            Some("Talla única.\n\nColor negro.")
        );
        assert_eq!(datos.precios, [precio(1, 59_900), precio(2, 99_000)]);
    }

    #[test]
    fn sin_ids_ni_precios_tambien_es_valido() {
        let datos = DatosProducto::nuevos("Gorra", "CO", &[], None, None, false, &[]).unwrap();
        assert!(datos.ids_dropi.is_empty() && datos.precios.is_empty() && !datos.activo);
    }

    #[test]
    fn junta_los_errores_de_todos_los_campos() {
        let errores = DatosProducto::nuevos(
            "x",
            "Colombia",
            &[0],
            Some(&"a".repeat(5001)),
            None,
            true,
            &[precio(21, 1000)],
        )
        .unwrap_err();
        let campos: Vec<&str> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(
            campos,
            ["nombre", "pais", "ids_dropi", "especificaciones", "precios"]
        );
    }

    #[test]
    fn los_precios_son_positivos_y_uno_por_cantidad() {
        let mensaje = |precios: &[PrecioPorCantidad]| {
            DatosProducto::nuevos("Gorra", "CO", &[], None, None, true, precios).unwrap_err()[0]
                .mensaje
                .clone()
        };
        assert_eq!(mensaje(&[precio(0, 1000)]), "La cantidad va de 1 a 20.");
        assert_eq!(mensaje(&[precio(1, 0)]), "Cada precio es mayor que cero.");
        assert_eq!(
            mensaje(&[precio(1, 1000), precio(1, 2000)]),
            "Cada cantidad lleva un solo precio."
        );
    }

    #[test]
    fn no_admite_mas_ids_de_los_permitidos() {
        let ids: Vec<i64> = (1..=51).collect();
        let errores = DatosProducto::nuevos("Gorra", "CO", &ids, None, None, true, &[]).unwrap_err();
        assert_eq!(errores[0].campo, "ids_dropi");
    }
}
