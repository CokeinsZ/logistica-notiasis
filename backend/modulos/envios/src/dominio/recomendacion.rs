//! Transportadora recomendada para una ciudad (ENV-01, ENV-02): la que mejor le funciona a la empresa
//! allí, con una alterna y una nota opcionales («Derocha Express solo si la bodega es de Bogotá»). La
//! ciudad es única en cada empresa (sin tildes ni mayúsculas), como en el sistema actual.

use nucleo::{ErrorDeCampo, texto};

use super::IdTransportadora;

/// Lo que se escribe de una recomendación, ya validado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosRecomendacion {
    pub(crate) ciudad: String,
    pub(crate) transportadora: IdTransportadora,
    pub(crate) alterna: Option<IdTransportadora>,
    pub(crate) nota: Option<String>,
}

impl DatosRecomendacion {
    pub(crate) fn nuevos(
        ciudad: &str,
        transportadora: i16,
        alterna: Option<i16>,
        nota: Option<&str>,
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
        if alterna == Some(transportadora) {
            errores.push(ErrorDeCampo::nuevo(
                "alterna_id",
                "La alterna debe ser otra transportadora.",
            ));
        }
        match (ciudad, nota) {
            (Some(ciudad), Some(nota)) if errores.is_empty() => Ok(Self {
                ciudad,
                transportadora: IdTransportadora::nuevo(transportadora),
                alterna: alterna.map(IdTransportadora::nuevo),
                nota,
            }),
            _ => Err(errores),
        }
    }
}

/// Nota corta de una recomendación o una oficina: hasta 300 caracteres.
pub(crate) fn nota_valida(nota: Option<&str>) -> Result<Option<String>, ErrorDeCampo> {
    texto::opcional("nota", nota, 300, "La nota puede tener hasta 300 caracteres.")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_recomendacion_valida_queda_limpia() {
        let datos = DatosRecomendacion::nuevos(
            "  Bogotá ",
            1,
            Some(6),
            Some(" Derocha  solo con bodega en Bogotá "),
        )
        .unwrap();
        assert_eq!(datos.ciudad, "Bogotá");
        assert_eq!(datos.transportadora, IdTransportadora::nuevo(1));
        assert_eq!(datos.alterna, Some(IdTransportadora::nuevo(6)));
        assert_eq!(datos.nota.as_deref(), Some("Derocha solo con bodega en Bogotá"));
        assert_eq!(
            DatosRecomendacion::nuevos("Cali", 1, None, Some("  "))
                .unwrap()
                .nota,
            None
        );
    }

    #[test]
    fn la_alterna_no_puede_ser_la_misma() {
        let errores = DatosRecomendacion::nuevos("Cali", 2, Some(2), None).unwrap_err();
        assert_eq!(errores[0].campo, "alterna_id");
    }

    #[test]
    fn junta_los_errores_de_ciudad_nota_y_alterna() {
        let errores = DatosRecomendacion::nuevos(" x ", 3, Some(3), Some(&"n".repeat(301))).unwrap_err();
        let campos: Vec<_> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, ["ciudad", "nota", "alterna_id"]);
    }
}
