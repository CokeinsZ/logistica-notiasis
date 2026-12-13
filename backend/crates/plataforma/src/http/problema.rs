use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use nucleo::{Categoria, ErrorDeAplicacion, ErrorDeCampo};
use serde::Serialize;

/// Error de una petición. Se responde como `application/problem+json` con un `codigo` estable que
/// el frontend puede usar y un `title` pensado para la persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorHttp {
    estado: StatusCode,
    codigo: &'static str,
    titulo: String,
    detalle: Option<String>,
    errores: Vec<ErrorDeCampo>,
}

/// Estado HTTP de cada categoría de error.
fn estado_de(categoria: Categoria) -> StatusCode {
    match categoria {
        Categoria::Validacion => StatusCode::UNPROCESSABLE_ENTITY,
        Categoria::NoAutenticado => StatusCode::UNAUTHORIZED,
        Categoria::Prohibido => StatusCode::FORBIDDEN,
        Categoria::NoEncontrado => StatusCode::NOT_FOUND,
        Categoria::Conflicto => StatusCode::CONFLICT,
        Categoria::DemasiadosIntentos => StatusCode::TOO_MANY_REQUESTS,
        Categoria::NoDisponible => StatusCode::SERVICE_UNAVAILABLE,
        Categoria::Interno => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

impl ErrorHttp {
    pub fn nuevo(estado: StatusCode, codigo: &'static str, titulo: impl Into<String>) -> Self {
        Self {
            estado,
            codigo,
            titulo: titulo.into(),
            detalle: None,
            errores: Vec::new(),
        }
    }

    pub fn con_detalle(mut self, detalle: impl Into<String>) -> Self {
        self.detalle = Some(detalle.into());
        self
    }

    pub fn no_encontrado() -> Self {
        Self::nuevo(StatusCode::NOT_FOUND, "no_encontrado", "El recurso no existe.")
    }

    pub fn origen_invalido() -> Self {
        Self::nuevo(
            StatusCode::FORBIDDEN,
            "origen_invalido",
            "La petición viene de un sitio no permitido.",
        )
    }

    pub fn no_disponible() -> Self {
        Self::nuevo(
            StatusCode::SERVICE_UNAVAILABLE,
            "no_disponible",
            "El servicio no está disponible en este momento. Intenta de nuevo en un minuto.",
        )
    }

    pub fn interno() -> Self {
        Self::nuevo(
            StatusCode::INTERNAL_SERVER_ERROR,
            "error_interno",
            "Ocurrió un error inesperado. Intenta de nuevo.",
        )
    }

    pub fn estado(&self) -> StatusCode {
        self.estado
    }

    pub fn codigo(&self) -> &'static str {
        self.codigo
    }
}

impl<E: ErrorDeAplicacion> From<E> for ErrorHttp {
    fn from(error: E) -> Self {
        let categoria = error.categoria();
        if categoria == Categoria::Interno {
            // El detalle técnico va a los logs, nunca a la respuesta.
            tracing::error!(codigo = error.codigo(), error = %error, "error interno");
            return Self::interno();
        }
        Self {
            estado: estado_de(categoria),
            codigo: error.codigo(),
            titulo: error.to_string(),
            detalle: None,
            errores: error.errores_de_campo(),
        }
    }
}

#[derive(Serialize)]
struct Problema<'a> {
    #[serde(rename = "type")]
    tipo: String,
    title: &'a str,
    status: u16,
    codigo: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'a str>,
    #[serde(skip_serializing_if = "<[ErrorDeCampo]>::is_empty")]
    errores: &'a [ErrorDeCampo],
}

impl IntoResponse for ErrorHttp {
    fn into_response(self) -> Response {
        let cuerpo = Problema {
            tipo: format!("/errores/{}", self.codigo.replace('_', "-")),
            title: &self.titulo,
            status: self.estado.as_u16(),
            codigo: self.codigo,
            detail: self.detalle.as_deref(),
            errores: &self.errores,
        };
        let mut respuesta = (self.estado, Json(cuerpo)).into_response();
        respuesta.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        respuesta
    }
}

/// Respuesta de toda ruta que no existe.
pub async fn ruta_no_encontrada() -> ErrorHttp {
    ErrorHttp::no_encontrado()
}

/// La ruta existe pero no con ese método: también en Problem Details (axum agrega la cabecera `Allow`).
pub async fn metodo_no_permitido() -> ErrorHttp {
    ErrorHttp::nuevo(
        StatusCode::METHOD_NOT_ALLOWED,
        "metodo_no_permitido",
        "La ruta no acepta ese método.",
    )
}

#[cfg(test)]
mod pruebas {
    use http_body_util::BodyExt;

    use super::*;

    #[derive(Debug, thiserror::Error)]
    enum ErrorEjemplo {
        #[error("Revisa los datos.")]
        Datos,
        #[error("se cayó algo con un detalle técnico")]
        Interno,
    }

    impl ErrorDeAplicacion for ErrorEjemplo {
        fn categoria(&self) -> Categoria {
            match self {
                Self::Datos => Categoria::Validacion,
                Self::Interno => Categoria::Interno,
            }
        }

        fn codigo(&self) -> &'static str {
            match self {
                Self::Datos => "datos_invalidos",
                Self::Interno => "error_interno",
            }
        }

        fn errores_de_campo(&self) -> Vec<ErrorDeCampo> {
            vec![ErrorDeCampo::nuevo("nombre", "Escribe el nombre.")]
        }
    }

    async fn cuerpo(respuesta: Response) -> serde_json::Value {
        let bytes = respuesta.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn un_error_de_validacion_es_422_con_sus_campos() {
        let respuesta = ErrorHttp::from(ErrorEjemplo::Datos).into_response();
        assert_eq!(respuesta.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            respuesta.headers()[header::CONTENT_TYPE],
            "application/problem+json"
        );
        let json = cuerpo(respuesta).await;
        assert_eq!(json["codigo"], "datos_invalidos");
        assert_eq!(json["type"], "/errores/datos-invalidos");
        assert_eq!(json["title"], "Revisa los datos.");
        assert_eq!(json["errores"][0]["campo"], "nombre");
    }

    #[tokio::test]
    async fn un_error_interno_no_muestra_su_detalle() {
        let json = cuerpo(ErrorHttp::from(ErrorEjemplo::Interno).into_response()).await;
        assert_eq!(json["status"], 500);
        assert!(!json.to_string().contains("detalle técnico"));
    }

    #[test]
    fn un_error_de_persistencia_sin_traducir_es_503_o_500() {
        use nucleo::ErrorPersistencia;
        assert_eq!(
            ErrorHttp::from(ErrorPersistencia::NoDisponible).estado(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            ErrorHttp::from(ErrorPersistencia::Otro("x".into())).estado(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }
}
