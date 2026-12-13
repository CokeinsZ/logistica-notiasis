//! Los motivos de cancelación de la empresa (CFG-04): los que se eligen al cancelar un pedido (GES-06).

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::Estado;
use crate::aplicacion::ErrorGestion;
use crate::aplicacion::puertos::Motivo;
use crate::dominio::motivo::DatosMotivo;

/// Por qué se cancela un pedido.
#[derive(Serialize, ToSchema)]
pub(crate) struct MotivoRespuesta {
    id: i64,
    #[schema(example = "Ya no lo quiere")]
    nombre: String,
    activo: bool,
    /// Los de menor orden salen primero.
    orden: i16,
    version: i32,
    /// En cuántas gestiones está: con una o más ya no se borra (se desactiva).
    gestiones: u32,
}

impl From<Motivo> for MotivoRespuesta {
    fn from(m: Motivo) -> Self {
        Self {
            id: m.id,
            nombre: m.datos.nombre,
            activo: m.datos.activo,
            orden: m.datos.orden,
            version: m.version,
            gestiones: m.gestiones,
        }
    }
}

fn activo_por_omision() -> bool {
    true
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct MotivoPeticion {
    /// De 2 a 60 caracteres.
    nombre: String,
    /// Si no viene, activo.
    #[serde(default = "activo_por_omision")]
    activo: bool,
    #[serde(default)]
    orden: i16,
}

impl MotivoPeticion {
    fn datos(&self) -> Result<DatosMotivo, ErrorGestion> {
        DatosMotivo::nuevo(&self.nombre, self.activo, self.orden).map_err(|e| ErrorGestion::Datos(vec![e]))
    }
}

/// Un motivo editado, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionMotivoPeticion {
    version: i32,
    #[serde(flatten)]
    motivo: MotivoPeticion,
}

/// Los motivos de cancelación (CFG-04): todos para un administrador; los activos para quien gestiona pedidos (con
/// alguno activo, cancelar pide uno).
#[utoipa::path(get, path = "/motivos", tag = "gestion",
    responses((status = 200, description = "Por orden y nombre", body = [MotivoRespuesta]),
              (status = 403, description = "Ni administrador ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn motivos(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<MotivoRespuesta>>, ErrorHttp> {
    let lista = casos.motivos(&actor).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Crear un motivo de cancelación (CFG-04, administrador). Hasta 30 activos.
#[utoipa::path(post, path = "/motivos", tag = "gestion", request_body = MotivoPeticion,
    responses((status = 201, description = "Creado", body = MotivoRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Ya hay uno con ese nombre (motivo_repetido) o ya hay 30 activos (demasiados_motivos)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_motivo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<MotivoPeticion>,
) -> Result<(StatusCode, Json<MotivoRespuesta>), ErrorHttp> {
    let creado = casos.crear_motivo(&actor, p.datos()?, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(creado.into())))
}

/// Editar un motivo de cancelación (CFG-04, administrador): nombre, activo y orden. El nombre nuevo se ve también
/// en los pedidos que ya lo tienen.
#[utoipa::path(put, path = "/motivos/{id}", tag = "gestion", params(("id" = i64, Path)),
    request_body = EdicionMotivoPeticion,
    responses((status = 200, description = "Editado", body = MotivoRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (motivo_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona lo cambió (registro_cambiado), nombre repetido (motivo_repetido) o ya hay 30 activos (demasiados_motivos)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_motivo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionMotivoPeticion>,
) -> Result<Json<MotivoRespuesta>, ErrorHttp> {
    let editado = casos
        .editar_motivo(&actor, id, p.version, p.motivo.datos()?, acceso.ip)
        .await?;
    Ok(Json(editado.into()))
}

/// Borrar un motivo de cancelación (CFG-04, administrador): solo si ningún pedido lo tiene (si ya se usó, se
/// desactiva).
#[utoipa::path(delete, path = "/motivos/{id}", tag = "gestion", params(("id" = i64, Path)),
    responses((status = 204, description = "Borrado"),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (motivo_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Ya está en pedidos cancelados (motivo_en_uso)", content_type = "application/problem+json")))]
pub(crate) async fn borrar_motivo(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.borrar_motivo(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}
