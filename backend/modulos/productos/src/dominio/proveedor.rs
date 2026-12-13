//! Proveedor de los productos de una empresa (PRO-05): su bodega y su contacto. La ciudad de la bodega
//! ayuda a elegir la transportadora («Derocha Express solo si la bodega es de Bogotá»). No se borran:
//! se desactivan, porque los productos los nombran.

use nucleo::{ErrorDeCampo, texto};

/// Lo que se escribe de un proveedor, ya validado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosProveedor {
    pub(crate) nombre: String,
    /// Su ID en Dropi.
    pub(crate) id_externo: Option<String>,
    pub(crate) ciudad_bodega: Option<String>,
    pub(crate) contacto: Option<String>,
    pub(crate) notas: Option<String>,
    pub(crate) activo: bool,
}

impl DatosProveedor {
    pub(crate) fn nuevos(
        nombre: &str,
        id_externo: Option<&str>,
        ciudad_bodega: Option<&str>,
        contacto: Option<&str>,
        notas: Option<&str>,
        activo: bool,
    ) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        let mut revisar = |resultado: Result<Option<String>, ErrorDeCampo>| {
            resultado.map_err(|e| errores.push(e)).ok().flatten()
        };
        let nombre = revisar(
            texto::obligatorio(
                "nombre",
                nombre,
                2..=120,
                "Escribe el nombre del proveedor (de 2 a 120 caracteres).",
            )
            .map(Some),
        );
        let id_externo = revisar(texto::opcional(
            "id_externo",
            id_externo,
            40,
            "El ID del proveedor puede tener hasta 40 caracteres.",
        ));
        let ciudad_bodega = revisar(texto::opcional(
            "ciudad_bodega",
            ciudad_bodega,
            80,
            "La ciudad de la bodega puede tener hasta 80 caracteres.",
        ));
        let contacto = revisar(texto::opcional(
            "contacto",
            contacto,
            200,
            "El contacto puede tener hasta 200 caracteres.",
        ));
        let notas = revisar(texto::parrafos(
            "notas",
            notas,
            1000,
            "Las notas pueden tener hasta 1000 caracteres.",
        ));
        match nombre {
            Some(nombre) if errores.is_empty() => Ok(Self {
                nombre,
                id_externo,
                ciudad_bodega,
                contacto,
                notas,
                activo,
            }),
            _ => Err(errores),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_proveedor_valido_queda_limpio() {
        let datos = DatosProveedor::nuevos(
            "  Bodega   Central ",
            Some(" 4521 "),
            Some("Bogotá"),
            Some(" "),
            Some("Despacha de lunes a sábado.\nNo trabaja festivos.  "),
            true,
        )
        .unwrap();
        assert_eq!(datos.nombre, "Bodega Central");
        assert_eq!(datos.id_externo.as_deref(), Some("4521"));
        assert_eq!(datos.contacto, None, "vacío es que no hay");
        assert_eq!(
            datos.notas.as_deref(),
            Some("Despacha de lunes a sábado.\nNo trabaja festivos.")
        );
    }

    #[test]
    fn junta_los_errores_de_todos_los_campos() {
        let largo = "x".repeat(201);
        let errores =
            DatosProveedor::nuevos("B", Some(&largo), Some(&largo), Some(&largo), None, true).unwrap_err();
        let campos: Vec<&str> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, ["nombre", "id_externo", "ciudad_bodega", "contacto"]);
    }
}
