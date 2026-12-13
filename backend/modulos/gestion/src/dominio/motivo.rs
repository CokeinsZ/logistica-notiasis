//! CFG-04 · Los motivos de cancelación de la empresa: al cancelar un pedido se elige uno (GES-06) y el desempeño los
//! cuenta por periodo y producto (REP-07).

use nucleo::ErrorDeCampo;
use nucleo::texto::obligatorio;

/// Hasta cuántos motivos activos tiene una empresa (la lista que ve quien cancela).
pub(crate) const MOTIVOS_ACTIVOS: usize = 30;

/// Un motivo por crear o editar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosMotivo {
    pub(crate) nombre: String,
    pub(crate) activo: bool,
    pub(crate) orden: i16,
}

impl DatosMotivo {
    pub(crate) fn nuevo(nombre: &str, activo: bool, orden: i16) -> Result<Self, ErrorDeCampo> {
        Ok(Self {
            nombre: obligatorio(
                "nombre",
                nombre,
                2..=60,
                "Escribe el motivo (de 2 a 60 caracteres).",
            )?,
            activo,
            orden,
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_nombre_va_de_2_a_60_caracteres_sin_espacios_de_mas() {
        assert_eq!(
            DatosMotivo::nuevo("  Ya no   lo quiere ", true, 0)
                .unwrap()
                .nombre,
            "Ya no lo quiere"
        );
        assert!(DatosMotivo::nuevo("x", true, 0).is_err());
        assert!(DatosMotivo::nuevo("   ", true, 0).is_err());
        assert!(DatosMotivo::nuevo(&"x".repeat(61), true, 0).is_err());
        assert_eq!(DatosMotivo::nuevo(&"x".repeat(60), false, 3).unwrap().orden, 3);
    }
}
