//! Notas del pedido con etiquetas (GES-10) y las etiquetas de la empresa (CFG-03).

use nucleo::ErrorDeCampo;
use nucleo::texto::{obligatorio, parrafos};

/// Largo máximo del texto de una nota.
pub(crate) const LARGO_NOTA: usize = 1_000;
/// Hasta cuántas etiquetas lleva una nota.
pub(crate) const ETIQUETAS_POR_NOTA: usize = 10;
/// Hasta cuántas etiquetas activas tiene una empresa (los botones rápidos de las notas).
pub(crate) const ETIQUETAS_ACTIVAS: usize = 40;

/// Una nota por escribir: texto, etiquetas o las dos cosas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosNota {
    pub(crate) texto: Option<String>,
    /// Sin repetir, en el orden en que se eligieron.
    pub(crate) etiquetas: Vec<i64>,
}

impl DatosNota {
    pub(crate) fn nueva(texto: Option<&str>, etiquetas: &[i64]) -> Result<Self, ErrorDeCampo> {
        let texto = parrafos("texto", texto, LARGO_NOTA, "La nota va hasta 1.000 caracteres.")?;
        let mut sin_repetir: Vec<i64> = Vec::new();
        for etiqueta in etiquetas {
            if !sin_repetir.contains(etiqueta) {
                sin_repetir.push(*etiqueta);
            }
        }
        if sin_repetir.len() > ETIQUETAS_POR_NOTA {
            return Err(ErrorDeCampo::nuevo(
                "etiquetas",
                "Una nota lleva hasta 10 etiquetas.",
            ));
        }
        if texto.is_none() && sin_repetir.is_empty() {
            return Err(ErrorDeCampo::nuevo(
                "texto",
                "Escribe algo o elige al menos una etiqueta.",
            ));
        }
        Ok(Self {
            texto,
            etiquetas: sin_repetir,
        })
    }
}

/// Una etiqueta por crear o editar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosEtiqueta {
    pub(crate) nombre: String,
    pub(crate) activa: bool,
    pub(crate) orden: i16,
}

impl DatosEtiqueta {
    pub(crate) fn nueva(nombre: &str, activa: bool, orden: i16) -> Result<Self, ErrorDeCampo> {
        Ok(Self {
            nombre: obligatorio(
                "nombre",
                nombre,
                1..=40,
                "Escribe el nombre de la etiqueta (hasta 40 caracteres).",
            )?,
            activa,
            orden,
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_nota_lleva_texto_o_etiquetas() {
        let nota = DatosNota::nueva(Some("  No contesta  \n"), &[3, 1, 3]).unwrap();
        assert_eq!(nota.texto.as_deref(), Some("No contesta"));
        assert_eq!(nota.etiquetas, [3, 1], "sin repetir");
        assert!(DatosNota::nueva(None, &[2]).is_ok());
        assert_eq!(DatosNota::nueva(Some("  "), &[]).unwrap_err().campo, "texto");
        let larga = "x".repeat(LARGO_NOTA + 1);
        assert_eq!(DatosNota::nueva(Some(&larga), &[1]).unwrap_err().campo, "texto");
        let muchas: Vec<i64> = (1..=11).collect();
        assert_eq!(DatosNota::nueva(None, &muchas).unwrap_err().campo, "etiquetas");
    }

    #[test]
    fn la_etiqueta_tiene_nombre_de_hasta_40() {
        assert_eq!(
            DatosEtiqueta::nueva("  No   contesta ", true, 0).unwrap().nombre,
            "No contesta"
        );
        assert!(DatosEtiqueta::nueva(" ", true, 0).is_err());
        assert!(DatosEtiqueta::nueva(&"x".repeat(41), true, 0).is_err());
    }
}
