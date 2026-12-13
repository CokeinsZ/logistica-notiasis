//! Cuerpos JSON, parámetros de consulta y de ruta que, si llegan mal, responden *Problem Details*
//! (los extractores de axum responden texto plano).

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Path, Query, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use serde::de::DeserializeOwned;

use super::problema::ErrorHttp;

/// Cuerpo JSON. Si no es JSON → 400 `cuerpo_invalido`; si no trae los datos esperados → 422
/// `datos_invalidos` con el detalle.
#[derive(Debug, Clone, Copy, Default)]
pub struct CuerpoJson<T>(pub T);

impl<S, T> FromRequest<S> for CuerpoJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ErrorHttp;

    async fn from_request(peticion: Request, estado: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(peticion, estado).await {
            Ok(Json(valor)) => Ok(Self(valor)),
            Err(JsonRejection::JsonDataError(error)) => Err(ErrorHttp::nuevo(
                StatusCode::UNPROCESSABLE_ENTITY,
                "datos_invalidos",
                "Revisa los datos enviados.",
            )
            .con_detalle(error.body_text())),
            Err(JsonRejection::MissingJsonContentType(_)) => Err(ErrorHttp::nuevo(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "tipo_de_contenido",
                "La petición debe enviar JSON (Content-Type: application/json).",
            )),
            Err(_) => Err(ErrorHttp::nuevo(
                StatusCode::BAD_REQUEST,
                "cuerpo_invalido",
                "El cuerpo de la petición no es JSON válido.",
            )),
        }
    }
}

/// Parámetros de consulta. Si no se entienden → 400 `consulta_invalida` con el detalle.
#[derive(Debug, Clone, Copy, Default)]
pub struct Consulta<T>(pub T);

impl<S, T> FromRequestParts<S> for Consulta<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ErrorHttp;

    async fn from_request_parts(partes: &mut Parts, estado: &S) -> Result<Self, Self::Rejection> {
        Query::<T>::from_request_parts(partes, estado)
            .await
            .map(|Query(valor)| Self(valor))
            .map_err(|error: QueryRejection| {
                ErrorHttp::nuevo(
                    StatusCode::BAD_REQUEST,
                    "consulta_invalida",
                    "Los parámetros de la consulta no son válidos.",
                )
                .con_detalle(error.body_text())
            })
    }
}

/// Parámetros de la ruta (`/miembros/{usuario}`). Si no se entienden (p. ej. `abc` donde va un
/// número) → 400 `ruta_invalida`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ruta<T>(pub T);

impl<S, T> FromRequestParts<S> for Ruta<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ErrorHttp;

    async fn from_request_parts(partes: &mut Parts, estado: &S) -> Result<Self, Self::Rejection> {
        Path::<T>::from_request_parts(partes, estado)
            .await
            .map(|Path(valor)| Self(valor))
            .map_err(|error: PathRejection| {
                ErrorHttp::nuevo(
                    StatusCode::BAD_REQUEST,
                    "ruta_invalida",
                    "La dirección pedida no es válida.",
                )
                .con_detalle(error.body_text())
            })
    }
}

#[cfg(test)]
mod pruebas {
    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, header};
    use axum::response::IntoResponse;
    use axum::routing::{get, post};
    use http_body_util::BodyExt;
    use serde::Deserialize;
    use tower::ServiceExt;

    use super::*;

    #[derive(Debug, Deserialize)]
    struct Datos {
        nombre: String,
    }

    async fn nombre(CuerpoJson(datos): CuerpoJson<Datos>) -> String {
        datos.nombre
    }

    async fn pagina(Consulta(datos): Consulta<Datos>) -> String {
        datos.nombre
    }

    async fn numero(Ruta(id): Ruta<i64>) -> String {
        id.to_string()
    }

    fn app() -> Router {
        Router::new()
            .route("/cuerpo", post(nombre))
            .route("/consulta", get(pagina))
            .route("/ruta/{id}", get(numero))
    }

    /// Estado, código del problema (o el texto de la respuesta si fue correcta) y si trae detalle.
    async fn pedir(peticion: Request<Body>) -> (StatusCode, String, bool) {
        let respuesta = app().oneshot(peticion).await.unwrap().into_response();
        let estado = respuesta.status();
        let es_problema = respuesta.headers()[header::CONTENT_TYPE] == "application/problem+json";
        let bytes = respuesta.into_body().collect().await.unwrap().to_bytes();
        if !es_problema {
            return (estado, String::from_utf8_lossy(&bytes).into_owned(), false);
        }
        let problema: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        (
            estado,
            problema["codigo"].as_str().unwrap_or_default().to_owned(),
            problema.get("detail").is_some(),
        )
    }

    fn post_json(cuerpo: &str, tipo: Option<&str>) -> Request<Body> {
        let mut peticion = Request::post("/cuerpo");
        if let Some(tipo) = tipo {
            peticion = peticion.header(header::CONTENT_TYPE, tipo);
        }
        peticion.body(Body::from(cuerpo.to_owned())).unwrap()
    }

    #[tokio::test]
    async fn el_cuerpo_json_responde_problem_details_segun_lo_que_falle() {
        let json = Some("application/json");
        assert_eq!(
            pedir(post_json(r#"{"nombre":"Ana"}"#, json)).await,
            (StatusCode::OK, "Ana".into(), false)
        );
        assert_eq!(
            pedir(post_json(r#"{"nombre":1}"#, json)).await,
            (StatusCode::UNPROCESSABLE_ENTITY, "datos_invalidos".into(), true)
        );
        assert_eq!(
            pedir(post_json("{nombre", json)).await,
            (StatusCode::BAD_REQUEST, "cuerpo_invalido".into(), false)
        );
        assert_eq!(
            pedir(post_json(r#"{"nombre":"Ana"}"#, None)).await,
            (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "tipo_de_contenido".into(),
                false
            )
        );
    }

    #[tokio::test]
    async fn la_consulta_y_la_ruta_responden_problem_details_si_no_se_entienden() {
        let get = |ruta: &str| Request::get(ruta).body(Body::empty()).unwrap();
        assert_eq!(
            pedir(get("/consulta?nombre=Ana")).await,
            (StatusCode::OK, "Ana".into(), false)
        );
        assert_eq!(
            pedir(get("/consulta")).await,
            (StatusCode::BAD_REQUEST, "consulta_invalida".into(), true)
        );
        assert_eq!(pedir(get("/ruta/7")).await, (StatusCode::OK, "7".into(), false));
        assert_eq!(
            pedir(get("/ruta/abc")).await,
            (StatusCode::BAD_REQUEST, "ruta_invalida".into(), true)
        );
    }
}
