//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traducen entre HTTP y los
//! casos de uso: sin reglas de negocio.
//!
//! - `cuentas`: las cuentas de Dropi de la empresa, el asistente de conexión y la prueba del token (solo
//!   administradores). El token entra, pero nunca sale: solo sus últimos 4.
//! - `sincronizacion`: el estado, las ejecuciones y pedir una sincronización o un pedido sin esperar (`202`).

mod cuentas;
mod sincronizacion;

use std::sync::Arc;

use plataforma::base_datos::UnidadDeTrabajo;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::CasosDeUso;

type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda sin
/// documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de una misma
/// ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(cuentas::paises_dropi))
        .routes(routes!(cuentas::cuentas_dropi, cuentas::crear_cuenta_dropi))
        .routes(routes!(cuentas::editar_cuenta_dropi))
        .routes(routes!(cuentas::probar_cuenta_dropi))
        .routes(routes!(sincronizacion::estado_de_sincronizacion))
        .routes(routes!(sincronizacion::ejecuciones_dropi))
        .routes(routes!(sincronizacion::pedir_sincronizacion))
        .routes(routes!(sincronizacion::refrescar_pedido))
}

#[derive(OpenApi)]
#[openapi(tags((name = "dropi", description = "Cuentas de Dropi de cada empresa y la sincronización de sus pedidos")))]
struct Documentacion;
