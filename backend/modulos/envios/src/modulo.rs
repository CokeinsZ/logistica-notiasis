//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use notificaciones::api::EventosPg;
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;

use crate::aplicacion::CasosDeUso;
use crate::aplicacion::puertos::DireccionesDePedidos;
use crate::http;
use crate::infraestructura::catalogo_pg::CatalogoPg;
use crate::infraestructura::envios_pg::EnviosPg;

#[derive(Debug, Clone)]
pub struct ModuloEnvios {
    casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
}

impl ModuloEnvios {
    /// `direcciones`: las de los pedidos, para contar los usos de las oficinas y proponer otras (ENV-09); la
    /// entrega `app` con `pedidos`.
    pub fn nuevo(pool: PgPool, direcciones: Arc<dyn DireccionesDePedidos<UnidadDeTrabajo>>) -> Self {
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                catalogo: Arc::new(CatalogoPg),
                empresas: Arc::new(EnviosPg),
                productos: Arc::new(EnviosPg),
                usos: Arc::new(EnviosPg),
                direcciones,
                auditoria: Arc::new(AuditoriaPg),
                eventos: Arc::new(EventosPg),
            }),
        }
    }

    /// Rutas del módulo, relativas a `/api/v1`.
    pub fn rutas(&self) -> Router {
        http::enrutador().with_state(self.casos.clone()).into()
    }

    /// Especificación OpenAPI de las rutas del módulo (relativas a `/api/v1`).
    pub fn documentacion() -> utoipa::openapi::OpenApi {
        http::enrutador().into_openapi()
    }
}
