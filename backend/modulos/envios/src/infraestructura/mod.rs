//! Adaptadores: implementan los puertos de `aplicacion`. SQLx no sale de esta carpeta.
//!
//! - `catalogo_pg`: catálogos compartidos (transportadoras, municipios y alias).
//! - `envios_pg`: recomendaciones y oficinas de cada empresa.
//! - `semilla`: los ejemplos de cada empresa nueva (ENV-07).

pub(crate) mod catalogo_pg;
pub(crate) mod envios_pg;
pub(crate) mod semilla;

use nucleo::ErrorPersistencia;

fn corrupto(que: &str) -> ErrorPersistencia {
    ErrorPersistencia::Otro(format!("valor inesperado en la base: {que}"))
}
