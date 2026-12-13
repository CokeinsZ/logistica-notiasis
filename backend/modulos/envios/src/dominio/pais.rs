//! País de los catálogos (ADR 0014): código ISO 3166-1 alfa-2 (`CO`, `GT`…). Las transportadoras, los
//! departamentos y los municipios son de un país. El catálogo de países llega en la fase 4; hasta
//! entonces las empresas trabajan con Colombia, el único país sembrado.

use nucleo::ErrorDeCampo;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Pais(String);

impl Pais {
    /// El país de las recomendaciones y oficinas de las empresas mientras no se elige por cuenta de
    /// Dropi (fase 4).
    pub(crate) fn inicial() -> Self {
        Self("CO".into())
    }

    pub(crate) fn nuevo(codigo: &str) -> Result<Self, ErrorDeCampo> {
        let codigo = codigo.trim();
        if codigo.len() == 2 && codigo.bytes().all(|b| b.is_ascii_uppercase()) {
            Ok(Self(codigo.to_owned()))
        } else {
            Err(ErrorDeCampo::nuevo(
                "pais",
                "El país es un código de dos letras en mayúscula (CO, GT…).",
            ))
        }
    }

    pub(crate) fn codigo(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_pais_es_un_codigo_de_dos_letras() {
        assert_eq!(Pais::nuevo(" GT ").unwrap().codigo(), "GT");
        assert_eq!(Pais::inicial().codigo(), "CO");
        for malo in ["co", "COL", "C", "", "C0"] {
            assert!(Pais::nuevo(malo).is_err(), "{malo}");
        }
    }
}
