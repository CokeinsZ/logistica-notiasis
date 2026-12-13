//! Cabeceras de seguridad de toda respuesta de la API.

use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

/// - `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`.
/// - `Content-Security-Policy: default-src 'none'; frame-ancestors 'none'`: la API responde datos,
///   nunca páginas que ejecuten algo.
/// - `Cache-Control: no-store` salvo que la ruta fije el suyo: los datos de una empresa no quedan
///   en cachés intermedias.
///
/// La política de contenido, `Referrer-Policy` y `Cache-Control` solo se ponen si la respuesta no
/// trae las suyas (las páginas del frontend traen una política propia).
pub async fn cabeceras_de_seguridad(peticion: Request, siguiente: Next) -> Response {
    let mut respuesta = siguiente.run(peticion).await;
    let cabeceras = respuesta.headers_mut();
    cabeceras.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    cabeceras.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    cabeceras
        .entry(header::REFERRER_POLICY)
        .or_insert(HeaderValue::from_static("no-referrer"));
    cabeceras
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(
            "default-src 'none'; frame-ancestors 'none'",
        ));
    cabeceras
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    respuesta
}

/// `Strict-Transport-Security` de un año, cuando el sitio se sirve por HTTPS.
pub async fn hsts(peticion: Request, siguiente: Next) -> Response {
    let mut respuesta = siguiente.run(peticion).await;
    respuesta.headers_mut().insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=31536000"),
    );
    respuesta
}
