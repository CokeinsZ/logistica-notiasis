//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Los códigos de los
//! enlaces van siempre en el cuerpo, nunca en la URL (las rutas quedan en los logs).

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::cookies::{cookie_borrada, cookie_de_sesion};
use plataforma::http::{ConSesion, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::puertos::Proposito;
use crate::aplicacion::{CasosDeUso, Credenciales, SesionIniciada};

type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda
/// sin documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de
/// una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(iniciar, consultar, cerrar))
        .routes(routes!(consultar_enlace))
        .routes(routes!(usar_enlace))
        .routes(routes!(cambiar_contrasena))
        .routes(routes!(mis_sesiones))
        .routes(routes!(cerrar_mi_sesion))
}

#[derive(OpenApi)]
#[openapi(tags((name = "acceso", description = "Sesiones, contraseñas y enlaces de activación")))]
struct Documentacion;

/// Usuario (o correo) y contraseña.
#[derive(Deserialize, ToSchema)]
struct CredencialesPeticion {
    usuario: String,
    contrasena: String,
    /// Mantener la sesión 30 días en este dispositivo.
    #[serde(default)]
    recordarme: bool,
}

/// La persona con sesión.
#[derive(Debug, Serialize, ToSchema)]
struct CuentaRespuesta {
    id: i64,
    nombre: String,
    es_superadministrador: bool,
}

#[derive(Deserialize, ToSchema)]
struct CodigoEnlacePeticion {
    /// Código del enlace (lo que va después de `#` en la dirección).
    codigo: String,
}

/// A quién pertenece un enlace.
#[derive(Serialize, ToSchema)]
struct EnlaceConsultadoRespuesta {
    proposito: Proposito,
    usuario: String,
    nombre: String,
}

#[derive(Deserialize, ToSchema)]
struct UsarEnlacePeticion {
    codigo: String,
    contrasena: String,
}

#[derive(Deserialize, ToSchema)]
struct CambioContrasenaPeticion {
    actual: String,
    nueva: String,
}

/// Una sesión abierta.
#[derive(Serialize, ToSchema)]
struct SesionRespuesta {
    id: i64,
    /// Es la sesión de esta petición.
    actual: bool,
    creada_en: String,
    ultimo_uso_en: String,
    ip: Option<String>,
    agente_usuario: Option<String>,
}

fn agente(cabeceras: &HeaderMap) -> Option<String> {
    cabeceras
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

/// Respuesta con la cookie de la sesión nueva.
fn con_cookie(sesion: SesionIniciada, https: bool) -> Response {
    let cuerpo = Json(CuentaRespuesta {
        id: sesion.cuenta.id.valor(),
        nombre: sesion.cuenta.nombre,
        es_superadministrador: sesion.cuenta.es_superadministrador,
    });
    match cookie_de_sesion(&sesion.token, https, sesion.max_edad) {
        Some(cookie) => ([(header::SET_COOKIE, cookie)], cuerpo).into_response(),
        None => ErrorHttp::interno().into_response(),
    }
}

/// Iniciar sesión (IDN-01). Deja la cookie de sesión.
#[utoipa::path(post, path = "/auth/sesion", tag = "acceso", request_body = CredencialesPeticion,
    responses(
        (status = 200, body = CuentaRespuesta, description = "Sesión iniciada (cookie)"),
        (status = 401, description = "credenciales_invalidas", content_type = "application/problem+json"),
        (status = 403, description = "cuenta_bloqueada", content_type = "application/problem+json"),
        (status = 429, description = "demasiados_intentos", content_type = "application/problem+json"),
    ))]
async fn iniciar(
    State(casos): State<Estado>,
    acceso: ContextoDeAcceso,
    cabeceras: HeaderMap,
    CuerpoJson(peticion): CuerpoJson<CredencialesPeticion>,
) -> Result<Response, ErrorHttp> {
    let sesion = casos
        .iniciar_sesion(Credenciales {
            usuario: peticion.usuario,
            contrasena: peticion.contrasena,
            recordarme: peticion.recordarme,
            ip: acceso.ip,
            agente_usuario: agente(&cabeceras),
        })
        .await?;
    // Entrar de nuevo con la cookie de otra sesión (la misma persona u otra) la cierra: la sesión nueva
    // siempre tiene su propio token y la anterior no queda viva sin cookie (ASVS 7.2.4).
    if let Some(anterior) = &acceso.token_sesion {
        casos.cerrar_sesion(anterior.exponer()).await?;
    }
    Ok(con_cookie(sesion, acceso.https))
}

/// La persona de la sesión actual (IDN-03).
#[utoipa::path(get, path = "/auth/sesion", tag = "acceso",
    responses((status = 200, description = "Correcto", body = CuentaRespuesta), (status = 401, description = "Sin sesión (sesion_requerida)", content_type = "application/problem+json")))]
async fn consultar(ConSesion(sesion): ConSesion) -> Json<CuentaRespuesta> {
    Json(CuentaRespuesta {
        id: sesion.usuario.valor(),
        nombre: sesion.nombre,
        es_superadministrador: sesion.es_superadministrador,
    })
}

/// Cerrar sesión (IDN-02): la revoca en el servidor, borra la cookie y le pide al navegador vaciar su caché de este
/// sitio, donde pueden quedar comprobantes que se vieron (ASVS 14.3.1).
#[utoipa::path(delete, path = "/auth/sesion", tag = "acceso", responses((status = 204, description = "Hecho")))]
async fn cerrar(State(casos): State<Estado>, acceso: ContextoDeAcceso) -> Result<Response, ErrorHttp> {
    if let Some(token) = &acceso.token_sesion {
        casos.cerrar_sesion(token.exponer()).await?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        [
            (header::SET_COOKIE, cookie_borrada(acceso.https)),
            (
                HeaderName::from_static("clear-site-data"),
                HeaderValue::from_static("\"cache\""),
            ),
        ],
    )
        .into_response())
}

/// A quién pertenece un enlace de activación o restablecimiento (no lo gasta).
#[utoipa::path(post, path = "/auth/enlace/consulta", tag = "acceso", request_body = CodigoEnlacePeticion,
    responses((status = 200, description = "Correcto", body = EnlaceConsultadoRespuesta), (status = 404, description = "enlace_invalido", content_type = "application/problem+json")))]
async fn consultar_enlace(
    State(casos): State<Estado>,
    CuerpoJson(peticion): CuerpoJson<CodigoEnlacePeticion>,
) -> Result<Json<EnlaceConsultadoRespuesta>, ErrorHttp> {
    let enlace = casos.consultar_enlace(&peticion.codigo).await?;
    Ok(Json(EnlaceConsultadoRespuesta {
        proposito: enlace.proposito,
        usuario: enlace.usuario,
        nombre: enlace.nombre,
    }))
}

/// Usar un enlace (IDN-05): define la contraseña y abre sesión.
#[utoipa::path(post, path = "/auth/enlace", tag = "acceso", request_body = UsarEnlacePeticion,
    responses(
        (status = 200, body = CuentaRespuesta, description = "Contraseña definida; sesión iniciada (cookie)"),
        (status = 404, description = "enlace_invalido", content_type = "application/problem+json"),
        (status = 422, description = "datos_invalidos", content_type = "application/problem+json"),
    ))]
async fn usar_enlace(
    State(casos): State<Estado>,
    acceso: ContextoDeAcceso,
    cabeceras: HeaderMap,
    CuerpoJson(peticion): CuerpoJson<UsarEnlacePeticion>,
) -> Result<Response, ErrorHttp> {
    let sesion = casos
        .usar_enlace(
            &peticion.codigo,
            peticion.contrasena,
            acceso.ip,
            agente(&cabeceras),
        )
        .await?;
    Ok(con_cookie(sesion, acceso.https))
}

/// Cambiar mi contraseña (IDN-04). Cierra mis demás sesiones.
#[utoipa::path(put, path = "/yo/contrasena", tag = "acceso", request_body = CambioContrasenaPeticion,
    responses((status = 204, description = "Hecho"), (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
async fn cambiar_contrasena(
    State(casos): State<Estado>,
    ConSesion(sesion): ConSesion,
    acceso: ContextoDeAcceso,
    CuerpoJson(peticion): CuerpoJson<CambioContrasenaPeticion>,
) -> Result<StatusCode, ErrorHttp> {
    casos
        .cambiar_contrasena(&sesion, peticion.actual, peticion.nueva, acceso.ip)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Mis sesiones abiertas (IDN-08).
#[utoipa::path(get, path = "/yo/sesiones", tag = "acceso", responses((status = 200, description = "Correcto", body = [SesionRespuesta])))]
async fn mis_sesiones(
    State(casos): State<Estado>,
    ConSesion(sesion): ConSesion,
) -> Result<Json<Vec<SesionRespuesta>>, ErrorHttp> {
    let sesiones = casos.mis_sesiones(&sesion).await?;
    Ok(Json(
        sesiones
            .into_iter()
            .map(|s| SesionRespuesta {
                actual: s.id == sesion.sesion,
                id: s.id,
                creada_en: s.creada_en.to_string(),
                ultimo_uso_en: s.ultimo_uso_en.to_string(),
                ip: s.ip,
                agente_usuario: s.agente_usuario,
            })
            .collect(),
    ))
}

/// Cerrar otra de mis sesiones (IDN-08).
#[utoipa::path(delete, path = "/yo/sesiones/{id}", tag = "acceso", params(("id" = i64, Path)),
    responses((status = 204, description = "Hecho"), (status = 404, description = "No existe", content_type = "application/problem+json")))]
async fn cerrar_mi_sesion(
    State(casos): State<Estado>,
    ConSesion(sesion): ConSesion,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.cerrar_mi_sesion(&sesion, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
