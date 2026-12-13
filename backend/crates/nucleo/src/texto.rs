//! Texto que escriben las personas (nombres, ciudades, direcciones, notas): se limpia y se valida su
//! largo antes de guardarlo. El largo se cuenta en caracteres, no en bytes («Envía» tiene 5).

use std::ops::RangeInclusive;

use crate::ErrorDeCampo;

/// Sin espacios al principio ni al final, y uno solo entre palabras.
pub fn espacios_simples(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Para comparar y buscar: en minúsculas, sin tildes y con un solo espacio entre palabras, como
/// `nucleo.normalizar` en la base («  Crema FACIAL nocturna » y «crema facial nocturna» son lo mismo).
pub fn normalizar(texto: &str) -> String {
    let sin_tildes: String = texto
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            otro => otro,
        })
        .collect();
    espacios_simples(&sin_tildes)
}

/// Texto de una línea obligatorio, ya limpio, de `largo` caracteres.
pub fn obligatorio(
    campo: &str,
    texto: &str,
    largo: RangeInclusive<usize>,
    mensaje: &str,
) -> Result<String, ErrorDeCampo> {
    let limpio = espacios_simples(texto);
    if largo.contains(&limpio.chars().count()) {
        Ok(limpio)
    } else {
        Err(ErrorDeCampo::nuevo(campo, mensaje))
    }
}

/// Texto de una línea opcional: vacío (o solo espacios) es `None`; si no, hasta `maximo` caracteres.
pub fn opcional(
    campo: &str,
    texto: Option<&str>,
    maximo: usize,
    mensaje: &str,
) -> Result<Option<String>, ErrorDeCampo> {
    let limpio = espacios_simples(texto.unwrap_or_default());
    match limpio.chars().count() {
        0 => Ok(None),
        n if n <= maximo => Ok(Some(limpio)),
        _ => Err(ErrorDeCampo::nuevo(campo, mensaje)),
    }
}

/// Texto de varias líneas (especificaciones, notas largas): conserva los saltos de línea y quita los
/// espacios del final de cada línea y los del principio y el final del texto. Vacío es `None`.
pub fn parrafos(
    campo: &str,
    texto: Option<&str>,
    maximo: usize,
    mensaje: &str,
) -> Result<Option<String>, ErrorDeCampo> {
    let lineas: Vec<&str> = texto.unwrap_or_default().lines().map(str::trim_end).collect();
    let limpio = lineas.join("\n").trim().to_owned();
    match limpio.chars().count() {
        0 => Ok(None),
        n if n <= maximo => Ok(Some(limpio)),
        _ => Err(ErrorDeCampo::nuevo(campo, mensaje)),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn deja_un_solo_espacio_entre_palabras() {
        assert_eq!(
            espacios_simples("  San   José\tde  Cúcuta \n"),
            "San José de Cúcuta"
        );
        assert_eq!(espacios_simples("   "), "");
    }

    #[test]
    fn normalizar_quita_tildes_mayusculas_y_espacios_de_mas() {
        assert_eq!(normalizar("  Crema FACIAL   Nocturna "), "crema facial nocturna");
        assert_eq!(normalizar("ÁRBOL Ñandú Pingüino"), "arbol nandu pinguino");
        assert_eq!(normalizar("\t"), "");
    }

    #[test]
    fn el_obligatorio_cuenta_caracteres_y_no_bytes() {
        assert_eq!(obligatorio("ciudad", " Envía ", 2..=5, "mal").unwrap(), "Envía");
        assert_eq!(
            obligatorio("ciudad", "Envíaa", 2..=5, "Entre 2 y 5.").unwrap_err(),
            ErrorDeCampo::nuevo("ciudad", "Entre 2 y 5.")
        );
        assert!(obligatorio("ciudad", "   ", 1..=5, "mal").is_err());
    }

    #[test]
    fn el_opcional_vacio_es_nada() {
        assert_eq!(opcional("nota", None, 10, "mal").unwrap(), None);
        assert_eq!(opcional("nota", Some("  \t "), 10, "mal").unwrap(), None);
        assert_eq!(
            opcional("nota", Some(" Solo  si la bodega "), 30, "mal").unwrap(),
            Some("Solo si la bodega".into())
        );
        assert_eq!(
            opcional("nota", Some("12345678901"), 10, "Hasta 10.").unwrap_err(),
            ErrorDeCampo::nuevo("nota", "Hasta 10.")
        );
    }

    #[test]
    fn los_parrafos_conservan_los_saltos_de_linea() {
        assert_eq!(
            parrafos(
                "especificaciones",
                Some("\n Talla única  \nColor negro\n\n"),
                100,
                "mal"
            )
            .unwrap(),
            Some("Talla única\nColor negro".into())
        );
        assert_eq!(
            parrafos("especificaciones", Some(" \n "), 100, "mal").unwrap(),
            None
        );
        assert!(parrafos("especificaciones", Some("abc"), 2, "mal").is_err());
    }
}
