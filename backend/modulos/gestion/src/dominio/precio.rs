//! GES-13 · Alerta de precio: si todas las líneas tienen su producto y un precio para su cantidad, vigente el
//! día en que se creó el pedido, y la suma no es lo que se cobró. Si a alguna línea le falta, no hay alerta
//! (no se puede saber cuánto debía ser).

/// Una línea con el precio del catálogo para su cantidad (el día del pedido), si lo hay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LineaConPrecio {
    pub(crate) nombre: String,
    pub(crate) cantidad: u32,
    pub(crate) precio: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AlertaDePrecio {
    pub(crate) cobrado: i64,
    pub(crate) esperado: i64,
    /// «2 x CREMA FACIAL + 1 x SERUM».
    pub(crate) detalle: String,
}

pub(crate) fn alerta_de_precio(lineas: &[LineaConPrecio], total: i64) -> Option<AlertaDePrecio> {
    if lineas.is_empty() {
        return None;
    }
    let esperado = lineas.iter().map(|l| l.precio).sum::<Option<i64>>()?;
    (esperado != total).then(|| AlertaDePrecio {
        cobrado: total,
        esperado,
        detalle: lineas
            .iter()
            .map(|l| format!("{} x {}", l.cantidad, l.nombre))
            .collect::<Vec<_>>()
            .join(" + "),
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn linea(nombre: &str, cantidad: u32, precio: Option<i64>) -> LineaConPrecio {
        LineaConPrecio {
            nombre: nombre.into(),
            cantidad,
            precio,
        }
    }

    #[test]
    fn avisa_si_la_suma_no_es_lo_cobrado() {
        let lineas = [linea("CREMA", 2, Some(99_000)), linea("SERUM", 1, Some(45_000))];
        assert_eq!(alerta_de_precio(&lineas, 144_000), None);
        assert_eq!(
            alerta_de_precio(&lineas, 120_000),
            Some(AlertaDePrecio {
                cobrado: 120_000,
                esperado: 144_000,
                detalle: "2 x CREMA + 1 x SERUM".into()
            })
        );
    }

    #[test]
    fn sin_precio_para_alguna_linea_no_hay_alerta() {
        let lineas = [linea("CREMA", 2, Some(99_000)), linea("SIN CATALOGO", 1, None)];
        assert_eq!(alerta_de_precio(&lineas, 1), None);
        assert_eq!(alerta_de_precio(&[], 1), None);
    }
}
