//! Construcción del módulo.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use notificaciones::api::EventosPg;
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;

use crate::aplicacion::CasosDeUso;
use crate::http;
use crate::infraestructura::postgres::AjustesPg;

#[derive(Debug, Clone)]
pub struct ModuloConfiguracion {
    casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
}

impl ModuloConfiguracion {
    pub fn nuevo(pool: PgPool) -> Self {
        Self {
            casos: Arc::new(CasosDeUso::nuevos(
                Arc::new(TransaccionesPg::nuevas(pool)),
                Arc::new(AjustesPg),
                Arc::new(AuditoriaPg),
                Arc::new(EventosPg),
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
