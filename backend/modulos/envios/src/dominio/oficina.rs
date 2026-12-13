//! Oficina donde el cliente reclama el pedido (ENV-03, ENV-04): la dirección se copia tal cual en
//! Dropi («RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87»). No se borran: se desactivan, porque
//! los pedidos y el conteo de usos (fase 8) las nombran.

use nucleo::{ErrorDeCampo, texto};

use super::IdTransportadora;
use super::recomendacion::nota_valida;

/// Lo que se escribe de una oficina, ya validado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosOficina {
    /// Vacío si no se sabe.
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) direccion: String,
    pub(crate) transportadora: Option<IdTransportadora>,
    pub(crate) nota: Option<String>,
    pub(crate) activa: bool,
}

impl DatosOficina {
    pub(crate) fn nuevos(
        departamento: Option<&str>,
        ciudad: &str,
        direccion: &str,
        transportadora: Option<i16>,
        nota: Option<&str>,
        activa: bool,
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        let departamento = texto::opcional(
            "departamento",
            departamento,
            60,
            "El departamento puede tener hasta 60 caracteres.",
        )
        .map_err(|e| errores.push(e))
        .ok();
        let ciudad = texto::obligatorio(
            "ciudad",
            ciudad,
            2..=80,
            "Escribe la ciudad (de 2 a 80 caracteres).",
        )
        .map_err(|e| errores.push(e))
        .ok();
        let direccion = texto::obligatorio(
            "direccion",
            direccion,
            5..=250,
            "Escribe la dirección de la oficina (de 5 a 250 caracteres).",
        )
        .map_err(|e| errores.push(e))
        .ok();
        let nota = nota_valida(nota).map_err(|e| errores.push(e)).ok();
        match (departamento, ciudad, direccion, nota) {
            (Some(departamento), Some(ciudad), Some(direccion), Some(nota)) if errores.is_empty() => {
                Ok(Self {
                    departamento: departamento.unwrap_or_default(),
                    ciudad,
                    direccion,
                    transportadora: transportadora.map(IdTransportadora::nuevo),
                    nota,
                    activa,
                })
            }
            _ => Err(errores),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_oficina_valida_queda_limpia() {
        let datos = DatosOficina::nuevos(
            Some(" Antioquia "),
            "Andes",
            " RECLAMA EN OFICINA -  AGE/ANDES/ANT/COL/KR 51 50 87 ",
            Some(4),
            None,
            true,
        )
        .unwrap();
        assert_eq!(datos.departamento, "Antioquia");
        assert_eq!(
            datos.direccion,
            "RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87"
        );
        assert_eq!(datos.transportadora, Some(IdTransportadora::nuevo(4)));
    }

    #[test]
    fn el_departamento_y_la_transportadora_son_opcionales() {
        let datos = DatosOficina::nuevos(None, "Doradal", "CL 23 25 30", None, None, false).unwrap();
        assert_eq!(datos.departamento, "");
        assert_eq!(datos.transportadora, None);
        assert!(!datos.activa);
    }

    #[test]
    fn exige_la_ciudad_y_la_direccion() {
        let errores = DatosOficina::nuevos(Some(&"d".repeat(61)), "", "KR 1", None, None, true).unwrap_err();
        let campos: Vec<_> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, ["departamento", "ciudad", "direccion"]);
    }
}
