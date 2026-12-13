//! CLI-04 · Las marcas de un cliente: lo que el equipo debe saber antes de confirmarle (salen como alerta en Mi día
//! y en la ficha, GES-14).

use nucleo::ErrorDeCampo;
use nucleo::texto::obligatorio;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TipoDeMarca {
    RequiereAnticipo,
    NoDespachar,
    Fraude,
    Preferente,
}

impl TipoDeMarca {
    /// Todas, en el orden en que se muestran.
    pub const TODAS: [Self; 4] = [
        Self::RequiereAnticipo,
        Self::NoDespachar,
        Self::Fraude,
        Self::Preferente,
    ];

    /// Clave estable (la de la base y la API).
    pub const fn clave(self) -> &'static str {
        match self {
            Self::RequiereAnticipo => "requiere_anticipo",
            Self::NoDespachar => "no_despachar",
            Self::Fraude => "fraude",
            Self::Preferente => "preferente",
        }
    }

    pub fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|t| t.clave() == clave)
    }
}

/// Una marca nueva, ya validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosMarca {
    pub(crate) tipo: TipoDeMarca,
    /// Por qué: lo leen las demás antes de llamar. De 3 a 500 caracteres.
    pub(crate) motivo: String,
}

impl DatosMarca {
    pub(crate) fn nueva(tipo: &str, motivo: &str) -> Result<Self, Vec<ErrorDeCampo>> {
        let tipo = TipoDeMarca::desde_clave(tipo)
            .ok_or_else(|| ErrorDeCampo::nuevo("tipo", "Elige una de las marcas."));
        let motivo = obligatorio(
            "motivo",
            motivo,
            3..=500,
            "Escribe por qué (de 3 a 500 caracteres): lo leen las demás antes de llamar.",
        );
        match (tipo, motivo) {
            (Ok(tipo), Ok(motivo)) => Ok(Self { tipo, motivo }),
            (tipo, motivo) => Err([tipo.err(), motivo.err()].into_iter().flatten().collect()),
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_clave_vuelve_a_su_tipo() {
        for tipo in TipoDeMarca::TODAS {
            assert_eq!(TipoDeMarca::desde_clave(tipo.clave()), Some(tipo));
        }
        assert_eq!(TipoDeMarca::desde_clave("vip"), None);
    }

    #[test]
    fn la_marca_lleva_tipo_y_motivo() {
        let marca = DatosMarca::nueva("fraude", "  Pidió con   otro nombre  ").unwrap();
        assert_eq!(marca.tipo, TipoDeMarca::Fraude);
        assert_eq!(marca.motivo, "Pidió con otro nombre");

        let errores = DatosMarca::nueva("vip", "no").unwrap_err();
        let campos: Vec<&str> = errores.iter().map(|e| e.campo.as_str()).collect();
        assert_eq!(campos, ["tipo", "motivo"]);
        assert!(DatosMarca::nueva("preferente", &"x".repeat(501)).is_err());
        assert!(DatosMarca::nueva("preferente", &"x".repeat(500)).is_ok());
    }
}
