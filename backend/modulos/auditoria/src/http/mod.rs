//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use nucleo::IdEmpresa;
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::{ConEmpresa, ConSuperadministrador, Consulta, ErrorHttp};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, OpenApi, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::CasosDeUso;
use crate::aplicacion::puertos::RegistroLeido;

type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda
/// sin documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de
/// una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(de_la_empresa))
        .routes(routes!(de_la_plataforma))
}

#[derive(OpenApi)]
#[openapi(tags((name = "auditoria", description = "Acciones sensibles por empresa y de plataforma")))]
struct Documentacion;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct Pagina {
    /// Registros con id menor a este (para la página siguiente).
    antes_de: Option<i64>,
    /// Cuántos (1 a 200; 50 por omisión).
    limite: Option<i64>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct PaginaPlataforma {
    /// Solo los de esta empresa; sin ella, los que no son de ninguna (accesos, altas).
    empresa: Option<i64>,
    antes_de: Option<i64>,
    limite: Option<i64>,
}

/// Un registro de auditoría.
#[derive(Debug, Serialize, ToSchema)]
struct RegistroRespuesta {
    id: i64,
    empresa_id: Option<i64>,
    /// RFC 3339 (UTC).
    #[schema(example = "2026-12-01T15:04:05Z")]
    ocurrido_en: String,
    /// `None`: lo hizo el sistema.
    usuario_id: Option<i64>,
    modulo: String,
    #[schema(example = "miembro.permisos_cambiados")]
    accion: String,
    entidad: String,
    entidad_id: String,
    #[schema(value_type = Option<Object>)]
    antes: Option<serde_json::Value>,
    #[schema(value_type = Option<Object>)]
    despues: Option<serde_json::Value>,
    ip: Option<String>,
}

impl From<RegistroLeido> for RegistroRespuesta {
    fn from(r: RegistroLeido) -> Self {
        Self {
            id: r.id,
            empresa_id: r.empresa_id,
            ocurrido_en: r.ocurrido_en.to_string(),
            usuario_id: r.usuario_id,
            modulo: r.modulo,
            accion: r.accion,
            entidad: r.entidad,
            entidad_id: r.entidad_id,
            antes: r.antes,
            despues: r.despues,
            ip: r.ip,
        }
    }
}

/// Auditoría de la empresa, de la más reciente a la más vieja (administradores).
#[utoipa::path(get, path = "/auditoria", tag = "auditoria", params(Pagina),
    responses(
        (status = 200, description = "Correcto", body = [RegistroRespuesta]),
        (status = 403, description = "No es administrador", content_type = "application/problem+json"),
    ))]
async fn de_la_empresa(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(pagina): Consulta<Pagina>,
) -> Result<Json<Vec<RegistroRespuesta>>, ErrorHttp> {
    let registros = casos
        .de_la_empresa(&actor, pagina.antes_de, pagina.limite.unwrap_or(50))
        .await?;
    Ok(Json(registros.into_iter().map(Into::into).collect()))
}

/// Auditoría de la plataforma (superadministradores).
#[utoipa::path(get, path = "/plataforma/auditoria", tag = "auditoria", params(PaginaPlataforma),
    responses((status = 200, description = "Correcto", body = [RegistroRespuesta])))]
async fn de_la_plataforma(
    State(casos): State<Estado>,
    ConSuperadministrador(sesion): ConSuperadministrador,
    Consulta(pagina): Consulta<PaginaPlataforma>,
) -> Result<Json<Vec<RegistroRespuesta>>, ErrorHttp> {
    let registros = casos
        .de_la_plataforma(
            &sesion,
            pagina.empresa.map(IdEmpresa::nuevo),
            pagina.antes_de,
            pagina.limite.unwrap_or(50),
        )
        .await?;
    Ok(Json(registros.into_iter().map(Into::into).collect()))
}
