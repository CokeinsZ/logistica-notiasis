//! Ayudas para las pruebas del crate.

/// Como `nucleo.normalizar` en la base, para los textos de las pruebas y de la semilla: sin
/// mayúsculas, tildes ni espacios de más.
pub(crate) fn normalizar(texto: &str) -> String {
    let sin_tildes: String = texto
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            otro => otro,
        })
        .collect();
    sin_tildes.split_whitespace().collect::<Vec<_>>().join(" ")
}
