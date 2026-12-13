//! Los estados de Dropi de la empresa y su grupo (PED-04, solo administradores). Cada estado nuevo llega con
//! el grupo que sugieren las reglas; el administrador puede asignarle otro, y sus pedidos pasan a él.

use axum::Json;
use axum::extract::State;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Estado, GrupoEstado};
use crate::aplicacion::puertos::EstadoExterno;

/// Un estado como lo escribe Dropi, con su grupo.
#[derive(Serialize, ToSchema)]
pub(crate) struct EstadoDropiRespuesta {
    id: i64,
    /// Los estados son de cada país.
    #[schema(example = "CO")]
    pais: String,
    #[schema(example = "PENDIENTE CONFIRMACION")]
    nombre: String,
    /// El que sugieren las reglas.
    grupo_sugerido: GrupoEstado,
    /// El que asignó un administrador (`null`: vale el sugerido).
    grupo_asignado: Option<GrupoEstado>,
    /// El que vale.
    grupo: GrupoEstado,
    /// Pedidos (sin retirar) que lo tienen ahora.
    pedidos: u32,
    /// Cuándo llegó por primera vez (RFC 3339).
    visto_primera_vez_en: String,
    version: i32,
}

impl From<EstadoExterno> for EstadoDropiRespuesta {
    fn from(e: EstadoExterno) -> Self {
        Self {
            grupo: e.grupo().into(),
            id: e.id,
            pais: e.pais,
            nombre: e.nombre,
            grupo_sugerido: e.grupo_sugerido.into(),
            grupo_asignado: e.grupo_asignado.map(Into::into),
            pedidos: e.pedidos,
            visto_primera_vez_en: e.visto_primera_vez_en.to_string(),
            version: e.version,
        }
    }
}

/// El grupo que se asigna a un estado, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct AsignacionDeGrupoPeticion {
    version: i32,
    /// `null` (o sin él): volver al sugerido.
    #[serde(default)]
    grupo_asignado: Option<GrupoEstado>,
}

/// Los estados que han llegado de Dropi, por país y nombre, con su grupo y cuántos pedidos tienen (PED-04).
#[utoipa::path(get, path = "/estados-dropi", tag = "pedidos",
    responses((status = 200, description = "Correcto", body = [EstadoDropiRespuesta]),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn estados_dropi(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<EstadoDropiRespuesta>>, ErrorHttp> {
    let estados = casos.estados(&actor).await?;
    Ok(Json(estados.into_iter().map(Into::into).collect()))
}

/// Asignar otro grupo a un estado, o volver al sugerido (PED-04). Sus pedidos pasan al grupo nuevo; su
/// historial no cambia. Queda en la auditoría.
#[utoipa::path(put, path = "/estados-dropi/{id}", tag = "pedidos", params(("id" = i64, Path)),
    request_body = AsignacionDeGrupoPeticion,
    responses((status = 200, description = "Correcto", body = EstadoDropiRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (estado_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona lo cambió (registro_cambiado)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn asignar_grupo_a_estado(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<AsignacionDeGrupoPeticion>,
) -> Result<Json<EstadoDropiRespuesta>, ErrorHttp> {
    let estado = casos
        .asignar_grupo(&actor, id, p.version, p.grupo_asignado.map(Into::into), acceso.ip)
        .await?;
    Ok(Json(estado.into()))
}
