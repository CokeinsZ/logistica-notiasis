//! Notas del pedido (GES-10) y las etiquetas de la empresa (CFG-03).

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConEmpresa, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Estado, NotaRespuesta};
use crate::aplicacion::ErrorGestion;
use crate::aplicacion::puertos::Etiqueta;
use crate::dominio::nota::{DatosEtiqueta, DatosNota};

#[derive(Deserialize, ToSchema)]
pub(crate) struct NotaPeticion {
    texto: Option<String>,
    /// Hasta 10 etiquetas activas.
    #[serde(default)]
    etiquetas: Vec<i64>,
}

/// Agregar una nota al pedido (GES-10), con texto, etiquetas o los dos. Guarda el estado del pedido en Dropi.
/// Pide `gestionar_pedidos`.
#[utoipa::path(post, path = "/pedidos/{id}/notas", tag = "gestion", params(("id" = i64, Path)),
    request_body = NotaPeticion,
    responses((status = 201, description = "Agregada", body = NotaRespuesta),
              (status = 403, description = "Sin `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "El pedido no existe (pedido_no_encontrado)", content_type = "application/problem+json"),
              (status = 422, description = "Sin texto ni etiquetas, o una etiqueta inactiva (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn agregar(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Ruta(pedido): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<NotaPeticion>,
) -> Result<(StatusCode, Json<NotaRespuesta>), ErrorHttp> {
    let datos =
        DatosNota::nueva(p.texto.as_deref(), &p.etiquetas).map_err(|e| ErrorGestion::Datos(vec![e]))?;
    let (nota, nombre) = casos.agregar_nota(&actor, pedido, datos).await?;
    let nombres = HashMap::from([(actor.usuario, nombre)]);
    Ok((StatusCode::CREATED, Json(NotaRespuesta::de(nota, None, &nombres))))
}

/// Borrar una nota (GES-10): queda en la base y en la auditoría. Pide `borrar_notas`.
#[utoipa::path(delete, path = "/notas/{id}", tag = "gestion", params(("id" = i64, Path)),
    responses((status = 204, description = "Borrada"),
              (status = 403, description = "Sin `borrar_notas` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe o ya se borró (nota_no_encontrada)", content_type = "application/problem+json")))]
pub(crate) async fn borrar(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.borrar_nota(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Un botón rápido de las notas.
#[derive(Serialize, ToSchema)]
pub(crate) struct EtiquetaRespuesta {
    id: i64,
    #[schema(example = "No contesta")]
    nombre: String,
    activa: bool,
    /// Las de menor orden salen primero.
    orden: i16,
    version: i32,
    /// En cuántas notas está: con una o más ya no se borra (se desactiva).
    notas: u32,
}

impl From<Etiqueta> for EtiquetaRespuesta {
    fn from(e: Etiqueta) -> Self {
        Self {
            id: e.id,
            nombre: e.datos.nombre,
            activa: e.datos.activa,
            orden: e.datos.orden,
            version: e.version,
            notas: e.notas,
        }
    }
}

fn activa_por_omision() -> bool {
    true
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct EtiquetaPeticion {
    nombre: String,
    /// Si no viene, activa.
    #[serde(default = "activa_por_omision")]
    activa: bool,
    #[serde(default)]
    orden: i16,
}

impl EtiquetaPeticion {
    fn datos(&self) -> Result<DatosEtiqueta, ErrorGestion> {
        DatosEtiqueta::nueva(&self.nombre, self.activa, self.orden).map_err(|e| ErrorGestion::Datos(vec![e]))
    }
}

/// Una etiqueta editada, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionEtiquetaPeticion {
    version: i32,
    #[serde(flatten)]
    etiqueta: EtiquetaPeticion,
}

/// Las etiquetas (CFG-03): todas para un administrador; las activas para quien gestiona pedidos.
#[utoipa::path(get, path = "/etiquetas", tag = "gestion",
    responses((status = 200, description = "Por orden y nombre", body = [EtiquetaRespuesta]),
              (status = 403, description = "Ni administrador ni `gestionar_pedidos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn etiquetas(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
) -> Result<Json<Vec<EtiquetaRespuesta>>, ErrorHttp> {
    let lista = casos.etiquetas(&actor).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Crear una etiqueta (CFG-03, administrador). Hasta 40 activas.
#[utoipa::path(post, path = "/etiquetas", tag = "gestion", request_body = EtiquetaPeticion,
    responses((status = 201, description = "Creada", body = EtiquetaRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Ya hay una con ese nombre (etiqueta_repetida) o ya hay 40 activas (demasiadas_etiquetas)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_etiqueta(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<EtiquetaPeticion>,
) -> Result<(StatusCode, Json<EtiquetaRespuesta>), ErrorHttp> {
    let creada = casos.crear_etiqueta(&actor, p.datos()?, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(creada.into())))
}

/// Editar una etiqueta (CFG-03, administrador): nombre, activa y orden.
#[utoipa::path(put, path = "/etiquetas/{id}", tag = "gestion", params(("id" = i64, Path)),
    request_body = EdicionEtiquetaPeticion,
    responses((status = 200, description = "Editada", body = EtiquetaRespuesta),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (etiqueta_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona la cambió (registro_cambiado), nombre repetido (etiqueta_repetida) o ya hay 40 activas (demasiadas_etiquetas)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_etiqueta(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionEtiquetaPeticion>,
) -> Result<Json<EtiquetaRespuesta>, ErrorHttp> {
    let editada = casos
        .editar_etiqueta(&actor, id, p.version, p.etiqueta.datos()?, acceso.ip)
        .await?;
    Ok(Json(editada.into()))
}

/// Borrar una etiqueta (CFG-03, administrador): solo si no está en ninguna nota (si ya se usó, se desactiva).
#[utoipa::path(delete, path = "/etiquetas/{id}", tag = "gestion", params(("id" = i64, Path)),
    responses((status = 204, description = "Borrada"),
              (status = 403, description = "No es administrador (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (etiqueta_no_encontrada)", content_type = "application/problem+json"),
              (status = 409, description = "Ya está en notas (etiqueta_en_uso)", content_type = "application/problem+json")))]
pub(crate) async fn borrar_etiqueta(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
) -> Result<StatusCode, ErrorHttp> {
    casos.borrar_etiqueta(&actor, id, acceso.ip).await?;
    Ok(StatusCode::NO_CONTENT)
}
