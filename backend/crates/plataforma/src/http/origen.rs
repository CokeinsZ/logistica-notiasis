//! Verificación de `Origin` contra CSRF.
//!
//! Junto con la cookie `SameSite=Strict` (fase 2), una petición que modifica datos solo se acepta
//! si viene del propio sitio. Los navegadores siempre envían `Origin` en esas peticiones; si no
//! viene (un cliente que no es navegador), no hay cookie de un tercero que aprovechar.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::problema::ErrorHttp;

/// Orígenes permitidos (`esquema://anfitrión[:puerto]`, sin barra final).
#[derive(Debug, Clone)]
pub struct OrigenesPermitidos(Arc<[String]>);

impl OrigenesPermitidos {
    pub fn nuevos(origenes: Vec<String>) -> Self {
        Self(origenes.into())
    }

    fn permite(&self, origen: &str) -> bool {
        self.0.iter().any(|o| o == origen)
    }
}

pub async fn verificar_origen(
    State(permitidos): State<OrigenesPermitidos>,
    peticion: Request,
    siguiente: Next,
) -> Response {
    let modifica = !matches!(*peticion.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if modifica && let Some(origen) = peticion.headers().get(header::ORIGIN) {
        let aceptado = origen.to_str().is_ok_and(|o| permitidos.permite(o));
        if !aceptado {
            return ErrorHttp::origen_invalido().into_response();
        }
    }
    siguiente.run(peticion).await
}

#[cfg(test)]
mod pruebas {
    use axum::Router;
    use axum::body::Body;
    use axum::http::StatusCode;
    use axum::middleware::from_fn_with_state;
    use axum::routing::post;
    use tower::ServiceExt;

    use super::*;

    async fn estado(origen: Option<&str>, metodo: Method) -> StatusCode {
        let app = Router::new()
            .route("/x", post(|| async { "ok" }).get(|| async { "ok" }))
            .layer(from_fn_with_state(
                OrigenesPermitidos::nuevos(vec!["https://logistica.ejemplo.co".into()]),
                verificar_origen,
            ));
        let mut peticion = Request::builder().method(metodo).uri("/x");
        if let Some(origen) = origen {
            peticion = peticion.header(header::ORIGIN, origen);
        }
        app.oneshot(peticion.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn rechaza_modificaciones_desde_otro_sitio() {
        assert_eq!(
            estado(Some("https://malicioso.example"), Method::POST).await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            estado(Some("https://logistica.ejemplo.co"), Method::POST).await,
            StatusCode::OK
        );
        assert_eq!(estado(None, Method::POST).await, StatusCode::OK);
        assert_eq!(
            estado(Some("https://malicioso.example"), Method::GET).await,
            StatusCode::OK
        );
    }
}
