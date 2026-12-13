//! Adaptadores: implementan los puertos de `aplicacion`. SQLx no sale de esta carpeta.
//!
//! - `postgres`: la tabla `archivos.archivo`.
//! - `disco`: el contenido, en `<carpeta>/<empresa>/<aleatorio>`.
//! - `firmas`: los enlaces de descarga, con HMAC-SHA256 y una clave derivada de `NOTIASIS_CLAVE_CIFRADO`.

pub(crate) mod disco;
pub(crate) mod firmas;
pub(crate) mod postgres;
