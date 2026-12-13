//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use std::sync::Arc;

use axum::Router;
use plataforma::base_datos::TransaccionesPg;
use sqlx::PgPool;

use crate::aplicacion::CasosDeUso;
use crate::http;
use crate::infraestructura::postgres::AuditoriaPg;

#[derive(Debug, Clone)]
pub struct ModuloAuditoria {
    casos: Arc<CasosDeUso<plataforma::base_datos::UnidadDeTrabajo>>,
}

impl ModuloAuditoria {
    pub fn nuevo(pool: PgPool) -> Self {
        Self {
            casos: Arc::new(CasosDeUso::nuevos(
                Arc::new(TransaccionesPg::nuevas(pool)),
                Arc::new(AuditoriaPg),
            )),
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
