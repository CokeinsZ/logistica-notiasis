//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traduce entre
//! HTTP y los casos de uso: sin reglas de negocio.
//!
//! - `marcas`: `GET` y `POST /clientes/{id}/marcas` y `DELETE /clientes/{cliente}/marcas/{id}` (CLI-04).

mod marcas;

use std::sync::Arc;

use plataforma::base_datos::UnidadDeTrabajo;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::CasosDeUso;

pub(crate) type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI: las dos salen de la misma lista. Cada ruta se
/// agrega con `.routes(routes!(manejador))`; un `routes!` junta solo los métodos de una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(marcas::marcas_del_cliente, marcas::marcar_cliente))
        .routes(routes!(marcas::quitar_marca))
}

#[derive(OpenApi)]
#[openapi(tags((name = "clientes", description = "Clientes de cada empresa, identificados por su celular, y sus marcas (CLI-04).")))]
struct Documentacion;
