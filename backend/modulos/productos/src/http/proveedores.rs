//! Proveedores de la empresa activa (PRO-05, `gestionar_productos`). Quien confirma los ve dentro de
//! cada producto.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use plataforma::http::{ConEmpresa, Consulta, ContextoDeAcceso, CuerpoJson, ErrorHttp, Ruta};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::{Estado, FiltroActivos, activo_por_omision, datos_invalidos};
use crate::aplicacion::puertos::Proveedor;
use crate::dominio::DatosProveedor;

#[derive(Serialize, ToSchema)]
pub(crate) struct ProveedorRespuesta {
    id: i64,
    #[schema(example = "Bodega Central")]
    nombre: String,
    /// Su ID en Dropi.
    id_externo: Option<String>,
    #[schema(example = "Bogotá")]
    ciudad_bodega: Option<String>,
    contacto: Option<String>,
    notas: Option<String>,
    activo: bool,
    version: i32,
    /// Cuántos productos lo tienen.
    productos: i64,
}

impl From<Proveedor> for ProveedorRespuesta {
    fn from(p: Proveedor) -> Self {
        Self {
            id: p.id,
            nombre: p.nombre,
            id_externo: p.id_externo,
            ciudad_bodega: p.ciudad_bodega,
            contacto: p.contacto,
            notas: p.notas,
            activo: p.activo,
            version: p.version,
            productos: p.productos,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub(crate) struct ProveedorPeticion {
    #[schema(example = "Bodega Central")]
    nombre: String,
    id_externo: Option<String>,
    ciudad_bodega: Option<String>,
    contacto: Option<String>,
    notas: Option<String>,
    /// `false` lo desactiva (no se borran). Si no viene, activo.
    #[serde(default = "activo_por_omision")]
    activo: bool,
}

impl ProveedorPeticion {
    fn datos(&self) -> Result<DatosProveedor, ErrorHttp> {
        DatosProveedor::nuevos(
            &self.nombre,
            self.id_externo.as_deref(),
            self.ciudad_bodega.as_deref(),
            self.contacto.as_deref(),
            self.notas.as_deref(),
            self.activo,
        )
        .map_err(datos_invalidos)
    }
}

/// Un proveedor editado, con la `version` que se leyó.
#[derive(Deserialize, ToSchema)]
pub(crate) struct EdicionProveedorPeticion {
    version: i32,
    #[serde(flatten)]
    proveedor: ProveedorPeticion,
}

/// Los proveedores de la empresa por nombre (PRO-05, `gestionar_productos`).
#[utoipa::path(get, path = "/proveedores", tag = "productos", params(FiltroActivos),
    responses((status = 200, description = "Correcto", body = [ProveedorRespuesta]),
              (status = 403, description = "Sin `gestionar_productos` (sin_permiso)", content_type = "application/problem+json")))]
pub(crate) async fn proveedores(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    Consulta(filtro): Consulta<FiltroActivos>,
) -> Result<Json<Vec<ProveedorRespuesta>>, ErrorHttp> {
    let lista = casos.proveedores(&actor, filtro.incluir_inactivos).await?;
    Ok(Json(lista.into_iter().map(Into::into).collect()))
}

/// Registrar un proveedor (PRO-05, `gestionar_productos`).
#[utoipa::path(post, path = "/proveedores", tag = "productos", request_body = ProveedorPeticion,
    responses((status = 201, description = "Creado", body = ProveedorRespuesta),
              (status = 403, description = "Sin `gestionar_productos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 409, description = "Ya hay uno con ese nombre (proveedor_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn crear_proveedor(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    CuerpoJson(p): CuerpoJson<ProveedorPeticion>,
) -> Result<(StatusCode, Json<ProveedorRespuesta>), ErrorHttp> {
    let creado = casos.crear_proveedor(&actor, p.datos()?, acceso.ip).await?;
    Ok((StatusCode::CREATED, Json(creado.into())))
}

/// Editar o desactivar un proveedor (PRO-05, `gestionar_productos`).
#[utoipa::path(put, path = "/proveedores/{id}", tag = "productos", params(("id" = i64, Path)),
    request_body = EdicionProveedorPeticion,
    responses((status = 200, description = "Correcto", body = ProveedorRespuesta),
              (status = 403, description = "Sin `gestionar_productos` (sin_permiso)", content_type = "application/problem+json"),
              (status = 404, description = "No existe (proveedor_no_encontrado)", content_type = "application/problem+json"),
              (status = 409, description = "Otra persona lo cambió (registro_cambiado) o ya hay otro con ese nombre (proveedor_repetido)", content_type = "application/problem+json"),
              (status = 422, description = "Datos inválidos (datos_invalidos)", content_type = "application/problem+json")))]
pub(crate) async fn editar_proveedor(
    State(casos): State<Estado>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
    Ruta(id): Ruta<i64>,
    CuerpoJson(p): CuerpoJson<EdicionProveedorPeticion>,
) -> Result<Json<ProveedorRespuesta>, ErrorHttp> {
    let datos = p.proveedor.datos()?;
    let editado = casos
        .editar_proveedor(&actor, id, p.version, datos, acceso.ip)
        .await?;
    Ok(Json(editado.into()))
}
