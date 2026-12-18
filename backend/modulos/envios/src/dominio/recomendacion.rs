//! Transportadora recomendada para una ciudad (ENV-01, ENV-02): la que mejor le funciona a la empresa
//! allí, con una alterna y una nota opcionales («Derocha Express solo si la bodega es de Bogotá»). La
//! ciudad es única en cada empresa (sin tildes ni mayúsculas), como en el sistema actual.
//!
//! La de la ciudad vale para todos los productos menos los que tienen otra allí ([`DeProductos`]): cada uno
//! sale de su bodega, y desde otra ciudad puede convenir otra transportadora. Un producto tiene a lo sumo una en
//! cada ciudad. La ciudad puede no tener una para todos («Ninguna»), solo la de algunos productos: entonces no
//! tiene alterna, y los demás productos quedan sin transportadora recomendada allí.

use std::collections::HashSet;

use nucleo::{ErrorDeCampo, texto};

use super::IdTransportadora;

/// Cuántos productos pueden tener otra transportadora en una misma ciudad.
const PRODUCTOS_POR_CIUDAD: usize = 300;

/// La transportadora de unos productos en una ciudad, como se escribe en el formulario.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ProductosEscritos<'a> {
    pub(crate) productos: &'a [i64],
    pub(crate) transportadora: i16,
    pub(crate) alterna: Option<i16>,
    pub(crate) nota: Option<&'a str>,
}

/// La transportadora de unos productos en una ciudad, en vez de la de los demás.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeProductos {
    /// Del catálogo de la empresa (IDs, de menor a mayor y sin repetir). Al menos uno.
    pub(crate) productos: Vec<i64>,
    pub(crate) transportadora: IdTransportadora,
    pub(crate) alterna: Option<IdTransportadora>,
    pub(crate) nota: Option<String>,
}

/// Lo que se escribe de una recomendación, ya validado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosRecomendacion {
    pub(crate) ciudad: String,
    /// La de todos los productos, menos los de `por_producto`. `None`: ninguna (solo la de `por_producto`, que
    /// entonces tiene al menos una; la ciudad no tiene alterna).
    pub(crate) transportadora: Option<IdTransportadora>,
    pub(crate) alterna: Option<IdTransportadora>,
    pub(crate) nota: Option<String>,
    /// Los productos que van con otra en esta ciudad. Cada uno está una sola vez.
    pub(crate) por_producto: Vec<DeProductos>,
}

impl DatosRecomendacion {
    pub(crate) fn nuevos(
        ciudad: &str,
        transportadora: Option<i16>,
        alterna: Option<i16>,
        nota: Option<&str>,
        por_producto: &[ProductosEscritos<'_>],
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        let ciudad = texto::obligatorio(
            "ciudad",
            ciudad,
            2..=80,
            "Escribe la ciudad (de 2 a 80 caracteres).",
        )
        .map_err(|e| errores.push(e))
        .ok();
        let nota = nota_valida(nota).map_err(|e| errores.push(e)).ok();
        match transportadora {
            Some(_) if alterna == transportadora => errores.push(alterna_repetida("alterna_id")),
            None if por_producto.is_empty() => errores.push(ErrorDeCampo::nuevo(
                "transportadora_id",
                "Elige la transportadora de la ciudad o la de algunos productos.",
            )),
            None if alterna.is_some() => errores.push(ErrorDeCampo::nuevo(
                "alterna_id",
                "Sin transportadora para la ciudad no hay alterna: elige primero la transportadora.",
            )),
            _ => {}
        }
        let por_producto = de_productos(por_producto, &mut errores);
        match (ciudad, nota) {
            (Some(ciudad), Some(nota)) if errores.is_empty() => Ok(Self {
                ciudad,
                transportadora: transportadora.map(IdTransportadora::nuevo),
                alterna: alterna.map(IdTransportadora::nuevo),
                nota,
                por_producto,
            }),
            _ => Err(errores),
        }
    }
}

/// El campo de una de las transportadoras por producto: la que va en el lugar `i` (desde 0), como en el JSON de la
/// petición.
pub(crate) fn campo_por_producto(i: usize, campo: &str) -> String {
    format!("por_producto.{i}.{campo}")
}

fn alterna_repetida(campo: &str) -> ErrorDeCampo {
    ErrorDeCampo::nuevo(campo, "La alterna debe ser otra transportadora.")
}

/// Valida las transportadoras por producto. Los errores van a `errores`, cada uno en el campo de la suya.
fn de_productos(escritas: &[ProductosEscritos<'_>], errores: &mut Vec<ErrorDeCampo>) -> Vec<DeProductos> {
    let mut vistos: HashSet<i64> = HashSet::new();
    let mut validas = Vec::with_capacity(escritas.len());
    for (i, e) in escritas.iter().enumerate() {
        let mut productos = e.productos.to_vec();
        productos.sort_unstable();
        productos.dedup();
        let error_de_productos = if productos.is_empty() {
            Some("Elige los productos que van con esta transportadora.")
        } else if productos.iter().any(|id| *id <= 0) {
            Some("Elige productos del catálogo.")
        } else if productos.iter().any(|id| vistos.contains(id)) {
            Some("Uno de estos productos ya va con otra transportadora en esta ciudad: déjalo en una sola.")
        } else {
            None
        };
        if let Some(mensaje) = error_de_productos {
            errores.push(ErrorDeCampo::nuevo(campo_por_producto(i, "productos"), mensaje));
        }
        vistos.extend(&productos);
        let nota = nota_valida(e.nota)
            .map_err(|error| {
                errores.push(ErrorDeCampo::nuevo(campo_por_producto(i, "nota"), error.mensaje));
            })
            .unwrap_or_default();
        if e.alterna == Some(e.transportadora) {
            errores.push(alterna_repetida(&campo_por_producto(i, "alterna_id")));
        }
        validas.push(DeProductos {
            productos,
            transportadora: IdTransportadora::nuevo(e.transportadora),
            alterna: e.alterna.map(IdTransportadora::nuevo),
            nota,
        });
    }
    if vistos.len() > PRODUCTOS_POR_CIUDAD {
        errores.push(ErrorDeCampo::nuevo(
            "por_producto",
            format!(
                "Hasta {PRODUCTOS_POR_CIUDAD} productos pueden ir con otra transportadora en una ciudad."
            ),
        ));
    }
    validas
}

/// Nota corta de una recomendación o una oficina: hasta 300 caracteres.
pub(crate) fn nota_valida(nota: Option<&str>) -> Result<Option<String>, ErrorDeCampo> {
    texto::opcional("nota", nota, 300, "La nota puede tener hasta 300 caracteres.")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn otra(productos: &[i64], transportadora: i16) -> ProductosEscritos<'_> {
        ProductosEscritos {
            productos,
            transportadora,
            alterna: None,
            nota: None,
        }
    }

    fn campos(errores: &[ErrorDeCampo]) -> Vec<&str> {
        errores.iter().map(|e| e.campo.as_str()).collect()
    }

    #[test]
    fn una_recomendacion_valida_queda_limpia() {
        let datos = DatosRecomendacion::nuevos(
            "  Bogotá ",
            Some(1),
            Some(6),
            Some(" Derocha  solo con bodega en Bogotá "),
            &[],
        )
        .unwrap();
        assert_eq!(datos.ciudad, "Bogotá");
        assert_eq!(datos.transportadora, Some(IdTransportadora::nuevo(1)));
        assert_eq!(datos.alterna, Some(IdTransportadora::nuevo(6)));
        assert_eq!(datos.nota.as_deref(), Some("Derocha solo con bodega en Bogotá"));
        assert!(datos.por_producto.is_empty(), "la misma para todos los productos");
        assert_eq!(
            DatosRecomendacion::nuevos("Cali", Some(1), None, Some("  "), &[])
                .unwrap()
                .nota,
            None
        );
    }

    #[test]
    fn la_alterna_no_puede_ser_la_misma() {
        let errores = DatosRecomendacion::nuevos("Cali", Some(2), Some(2), None, &[]).unwrap_err();
        assert_eq!(errores[0].campo, "alterna_id");
    }

    #[test]
    fn junta_los_errores_de_ciudad_nota_y_alterna() {
        let errores =
            DatosRecomendacion::nuevos(" x ", Some(3), Some(3), Some(&"n".repeat(301)), &[]).unwrap_err();
        assert_eq!(campos(&errores), ["ciudad", "nota", "alterna_id"]);
    }

    #[test]
    fn unos_productos_van_con_otra_transportadora_en_la_ciudad() {
        let datos = DatosRecomendacion::nuevos(
            "Cali",
            Some(1),
            None,
            None,
            &[
                ProductosEscritos {
                    productos: &[9, 3, 9],
                    transportadora: 2,
                    alterna: Some(1),
                    nota: Some("  Sale de  Bogotá "),
                },
                // La misma de la ciudad también se admite: si la de la ciudad cambia, este producto sigue con ella.
                otra(&[5], 1),
            ],
        )
        .unwrap();
        assert_eq!(
            datos.por_producto,
            [
                DeProductos {
                    productos: vec![3, 9],
                    transportadora: IdTransportadora::nuevo(2),
                    alterna: Some(IdTransportadora::nuevo(1)),
                    nota: Some("Sale de Bogotá".into()),
                },
                DeProductos {
                    productos: vec![5],
                    transportadora: IdTransportadora::nuevo(1),
                    alterna: None,
                    nota: None,
                },
            ]
        );
    }

    #[test]
    fn la_ciudad_puede_no_tener_transportadora_si_algunos_productos_la_tienen() {
        let datos = DatosRecomendacion::nuevos(
            "Cali",
            None,
            None,
            Some("Los demás, sin recomendar"),
            &[otra(&[7], 2)],
        )
        .unwrap();
        assert_eq!(datos.transportadora, None);
        assert_eq!(datos.por_producto[0].transportadora, IdTransportadora::nuevo(2));

        // Sin la de la ciudad ni la de ningún producto no hay nada que recomendar.
        let errores = DatosRecomendacion::nuevos("Cali", None, None, None, &[]).unwrap_err();
        assert_eq!(campos(&errores), ["transportadora_id"]);
        // Ni alterna de la ciudad.
        let errores = DatosRecomendacion::nuevos("Cali", None, Some(3), None, &[otra(&[7], 2)]).unwrap_err();
        assert_eq!(campos(&errores), ["alterna_id"]);
    }

    #[test]
    fn un_producto_va_con_una_sola_transportadora_en_la_ciudad() {
        let errores = DatosRecomendacion::nuevos(
            "Cali",
            Some(1),
            None,
            None,
            &[otra(&[3, 4], 2), otra(&[5], 3), otra(&[4], 4)],
        )
        .unwrap_err();
        assert_eq!(campos(&errores), ["por_producto.2.productos"]);
        assert!(
            errores[0].mensaje.contains("déjalo en una sola"),
            "{}",
            errores[0].mensaje
        );
    }

    #[test]
    fn cada_error_dice_en_cual_transportadora_por_producto_esta() {
        let larga = "n".repeat(301);
        let errores = DatosRecomendacion::nuevos(
            "",
            Some(1),
            None,
            None,
            &[
                otra(&[3], 2),
                otra(&[], 2),
                ProductosEscritos {
                    productos: &[0],
                    transportadora: 2,
                    alterna: Some(2),
                    nota: Some(&larga),
                },
            ],
        )
        .unwrap_err();
        assert_eq!(
            campos(&errores),
            [
                "ciudad",
                "por_producto.1.productos",
                "por_producto.2.productos",
                "por_producto.2.nota",
                "por_producto.2.alterna_id"
            ]
        );
    }

    #[test]
    fn hasta_300_productos_por_ciudad() {
        let muchos: Vec<i64> = (1..=301).collect();
        let errores =
            DatosRecomendacion::nuevos("Cali", Some(1), None, None, &[otra(&muchos, 2)]).unwrap_err();
        assert_eq!(campos(&errores), ["por_producto"]);
        assert!(DatosRecomendacion::nuevos("Cali", Some(1), None, None, &[otra(&muchos[1..], 2)]).is_ok());
    }
}
