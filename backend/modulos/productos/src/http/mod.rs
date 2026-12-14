//! Rutas HTTP del módulo (relativas a `/api/v1`) y su documentación OpenAPI. Solo traducen entre
//! HTTP y los casos de uso: sin reglas de negocio.
//!
//! - `productos`: los productos con sus IDs de Dropi y precios (PRO-01 a PRO-03), y los que se agregan de una
//!   vez desde los pedidos (PED-08).
//! - `proveedores`: los proveedores de la empresa (PRO-05).
//!
//! Al editar se envía la `version` que se leyó: si otra persona cambió el registro, 409
//! `registro_cambiado`. No hay `DELETE`: productos y proveedores se desactivan (`activo: false`).

mod productos;
mod proveedores;

use std::sync::Arc;

use nucleo::ErrorDeCampo;
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::http::ErrorHttp;
use serde::Deserialize;
use utoipa::{IntoParams, OpenApi};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::aplicacion::{CasosDeUso, ErrorProductos};

type Estado = Arc<CasosDeUso<UnidadDeTrabajo>>;

/// Rutas del módulo con su documentación OpenAPI. Las dos salen de la misma lista: una ruta no queda
/// sin documentar (ni fuera de la matriz de acceso de `app`). Cada `routes!` junta solo los métodos de
/// una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter<Estado> {
    OpenApiRouter::with_openapi(Documentacion::openapi())
        .routes(routes!(productos::productos, productos::crear_producto))
        .routes(routes!(productos::agregar_productos))
        .routes(routes!(productos::editar_producto))
        .routes(routes!(productos::historial_de_precios))
        .routes(routes!(proveedores::proveedores, proveedores::crear_proveedor))
        .routes(routes!(proveedores::editar_proveedor))
}

#[derive(OpenApi)]
#[openapi(tags((name = "productos", description = "Productos de cada empresa: IDs de Dropi, precios por cantidad con vigencia y proveedores")))]
struct Documentacion;

/// Los datos de una petición no son válidos: 422 con los campos (como los demás errores de datos).
fn datos_invalidos(errores: Vec<ErrorDeCampo>) -> ErrorHttp {
    ErrorProductos::Datos(errores).into()
}

/// Lo que se crea sin decir lo contrario queda activo.
fn activo_por_omision() -> bool {
    true
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct FiltroActivos {
    /// Incluir los desactivados (solo para quien tiene `gestionar_productos`).
    #[serde(default)]
    incluir_inactivos: bool,
}
