//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use notificaciones::api::EventosPg;
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;

use crate::aplicacion::CasosDeUso;
use crate::http;
use crate::infraestructura::novedades::MotivosPg;
use crate::infraestructura::postgres::PedidosPg;

#[derive(Debug, Clone)]
pub struct ModuloPedidos {
    casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
}

impl ModuloPedidos {
    pub fn nuevo(pool: PgPool) -> Self {
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                repositorio: Arc::new(PedidosPg),
                motivos: Arc::new(MotivosPg),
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
