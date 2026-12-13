//! El frontend compilado (Astro, archivos estáticos) servido por la misma API. En producción,
//! Traefik (Dokploy) publica un solo servicio: la app, sus páginas y `/api` (ADR 0013).
//!
//! - `/app/*`: la SPA. Una ruta que no es un archivo recibe `/app/index.html`.
//! - Lo demás: el archivo pedido (o su `index.html`); si no existe, la página 404 con estado 404.
//! - Páginas: su propia política de contenido (CSP). `/_astro/*`: caché de un año (llevan huella).
//! - Lo que es texto (HTML, CSS, JS, SVG) dice que va en UTF-8 (ASVS 4.1.1).

use std::path::{Path, PathBuf};

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::{Next, from_fn};
use axum::response::Response;
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};

/// La política de las páginas: solo recursos del propio sitio, nada en línea.
const CSP_PAGINAS: &str = "default-src 'self'; img-src 'self' data:; connect-src 'self'; style-src 'self'; \
                           script-src 'self'; font-src 'self'; frame-ancestors 'none'; base-uri 'none'; \
                           form-action 'self'; object-src 'none'";

/// `text/html` → `text/html; charset=utf-8`: el frontend compilado está todo en UTF-8. Solo los tipos de texto
/// (`text/*`, `*/xml`, `*+xml`) y si no traen ya su `charset`.
fn con_charset(tipo: &HeaderValue) -> Option<HeaderValue> {
    let texto = tipo.to_str().ok()?;
    let minusculas = texto.to_ascii_lowercase();
    let esencia = minusculas.split(';').next().unwrap_or_default().trim();
    let es_texto = esencia.starts_with("text/") || esencia.ends_with("/xml") || esencia.ends_with("+xml");
    if !es_texto || minusculas.contains("charset=") {
        return None;
    }
    HeaderValue::from_str(&format!("{texto}; charset=utf-8")).ok()
}

async fn cabeceras_web(peticion: Request, siguiente: Next) -> Response {
    let inmutable = peticion.uri().path().starts_with("/_astro/");
    let mut respuesta = siguiente.run(peticion).await;
    let cabeceras = respuesta.headers_mut();
    if let Some(tipo) = cabeceras.get(header::CONTENT_TYPE).and_then(con_charset) {
        cabeceras.insert(header::CONTENT_TYPE, tipo);
    }
    cabeceras.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP_PAGINAS),
    );
    cabeceras.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    cabeceras.insert(
        "permissions-policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    cabeceras.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if inmutable {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    respuesta
}

/// El directorio del frontend, si tiene una compilación (con `index.html`).
pub fn directorio(ruta: &Path) -> Option<PathBuf> {
    ruta.join("index.html").is_file().then(|| ruta.to_path_buf())
}

/// Rutas del frontend, para usar como respaldo de todo lo que no es `/api`.
pub fn rutas(directorio: &Path) -> Router {
    // En /app no se sirven carpetas: `/app/equipo` entrega la app directamente, sin redirigir a
    // `/app/equipo/` (las páginas que Astro genera para cada ruta son la misma app).
    let spa = ServeDir::new(directorio)
        .append_index_html_on_directories(false)
        .fallback(ServeFile::new(directorio.join("app/index.html")));
    let sitio = ServeDir::new(directorio).not_found_service(ServeFile::new(directorio.join("404.html")));
    Router::new()
        .route_service("/app", spa.clone())
        .route_service("/app/{*resto}", spa)
        .fallback_service(sitio)
        .layer(from_fn(cabeceras_web))
        .layer(CompressionLayer::new())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_el_texto_sin_charset_recibe_utf_8() {
        let con = |tipo: &'static str| con_charset(&HeaderValue::from_static(tipo));
        assert_eq!(con("text/css").unwrap(), "text/css; charset=utf-8");
        assert_eq!(con("image/svg+xml").unwrap(), "image/svg+xml; charset=utf-8");
        assert_eq!(con("application/xml").unwrap(), "application/xml; charset=utf-8");
        for tipo in [
            "text/html; charset=utf-8",
            "text/plain;Charset=ISO-8859-1",
            "image/png",
            "application/json",
        ] {
            assert_eq!(con(tipo), None, "{tipo}");
        }
    }
}
