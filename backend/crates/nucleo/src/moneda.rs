//! Las monedas de los pedidos (ADR 0014): los montos se guardan en la unidad menor de su moneda.

/// Cuántos decimales tiene una moneda (ISO 4217): el peso colombiano, el chileno y el guaraní no tienen (como en
/// Dropi); las demás, dos.
pub fn decimales(moneda: &str) -> u32 {
    match moneda {
        "COP" | "CLP" | "PYG" => 0,
        _ => 2,
    }
}

/// Un monto en la unidad mayor (para una hoja de cálculo): `12345` en GTQ es `123.45`.
#[allow(clippy::cast_precision_loss)]
pub fn en_unidad_mayor(valor: i64, moneda: &str) -> f64 {
    valor as f64 / 10_f64.powi(i32::try_from(decimales(moneda)).unwrap_or(0))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_pesos_no_tienen_decimales_y_los_quetzales_dos() {
        assert_eq!((decimales("COP"), decimales("GTQ"), decimales("USD")), (0, 2, 2));
        assert!((en_unidad_mayor(12_345, "GTQ") - 123.45).abs() < 1e-9);
        assert!((en_unidad_mayor(59_900, "COP") - 59_900.0).abs() < 1e-9);
    }
}
