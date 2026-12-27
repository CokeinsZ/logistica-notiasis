//! Un archivo para descargar (PED-11, ENV-11, LOG-09): con su tipo y su nombre, y sin guardarse en ninguna caché.

use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};

/// El tipo de un libro de Excel.
pub const TIPO_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// La respuesta con el archivo: el navegador lo guarda con `nombre`.
pub fn descarga(nombre: &str, tipo: &'static str, contenido: Vec<u8>) -> Response {
    let disposicion = HeaderValue::from_str(&format!("attachment; filename=\"{nombre}\""))
        .unwrap_or(HeaderValue::from_static("attachment"));
    (
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(tipo)),
            (header::CONTENT_DISPOSITION, disposicion),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        contenido,
    )
        .into_response()
}
