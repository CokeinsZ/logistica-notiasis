//! GES-17 · Anticipos recibidos: cuánto pagó el cliente por adelantado, por qué medio y, si se tiene, la
//! imagen o el PDF del comprobante (lo guarda `archivos`). Uno vigente por pedido.

use nucleo::ErrorDeCampo;
use nucleo::texto::opcional;

/// El tope de un anticipo (como el monto de los ajustes).
pub(crate) const MONTO_MAXIMO: i64 = 10_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MedioDePago {
    Nequi,
    Daviplata,
    Bancolombia,
    Transferencia,
    Efectivo,
    Otro,
}

impl MedioDePago {
    pub(crate) const TODOS: [Self; 6] = [
        Self::Nequi,
        Self::Daviplata,
        Self::Bancolombia,
        Self::Transferencia,
        Self::Efectivo,
        Self::Otro,
    ];

    /// Clave estable (la de `gestion.medio_pago` y la API).
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::Nequi => "nequi",
            Self::Daviplata => "daviplata",
            Self::Bancolombia => "bancolombia",
            Self::Transferencia => "transferencia",
            Self::Efectivo => "efectivo",
            Self::Otro => "otro",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|m| m.clave() == clave)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosAnticipo {
    /// En la unidad menor de la moneda del pedido.
    pub(crate) monto: i64,
    pub(crate) medio: MedioDePago,
    /// El número de la transacción, si lo hay.
    pub(crate) referencia: Option<String>,
    /// El comprobante ya subido (`archivos`).
    pub(crate) comprobante: Option<i64>,
}

impl DatosAnticipo {
    pub(crate) fn nuevos(
        monto: i64,
        medio: MedioDePago,
        referencia: Option<&str>,
        comprobante: Option<i64>,
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        if !(1..=MONTO_MAXIMO).contains(&monto) {
            errores.push(ErrorDeCampo::nuevo(
                "monto",
                "Escribe cuánto pagó (de $1 a $10.000.000).",
            ));
        }
        let referencia = opcional(
            "referencia",
            referencia,
            80,
            "La referencia va hasta 80 caracteres.",
        )
        .map_err(|e| errores.push(e))
        .ok()
        .flatten();
        if !errores.is_empty() {
            return Err(errores);
        }
        Ok(Self {
            monto,
            medio,
            referencia,
            comprobante,
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn monto_positivo_y_referencia_corta() {
        let datos = DatosAnticipo::nuevos(5_000, MedioDePago::Nequi, Some(" M123 "), Some(9)).unwrap();
        assert_eq!(datos.referencia.as_deref(), Some("M123"));
        for monto in [0, -1, MONTO_MAXIMO + 1] {
            assert_eq!(
                DatosAnticipo::nuevos(monto, MedioDePago::Otro, None, None).unwrap_err()[0].campo,
                "monto"
            );
        }
        let larga = "x".repeat(81);
        assert_eq!(
            DatosAnticipo::nuevos(5_000, MedioDePago::Otro, Some(&larga), None).unwrap_err()[0].campo,
            "referencia"
        );
    }

    #[test]
    fn las_claves_de_los_medios_van_y_vuelven() {
        for medio in MedioDePago::TODOS {
            assert_eq!(MedioDePago::desde_clave(medio.clave()), Some(medio));
        }
        assert_eq!(MedioDePago::desde_clave("cheque"), None);
    }
}
