//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use notificaciones::api::EventosPg;
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;

use crate::api::Equipo;
use crate::aplicacion::CasosDeUso;
use crate::http;
use crate::infraestructura::postgres::MarcasPg;

#[derive(Debug, Clone)]
pub struct ModuloClientes {
    casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
}

impl ModuloClientes {
    /// `equipo`: los nombres de las personas de la empresa (de `empresas`, por la raíz de composición).
    pub fn nuevo(pool: PgPool, equipo: Arc<dyn Equipo<UnidadDeTrabajo>>) -> Self {
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                marcas: Arc::new(MarcasPg),
                equipo,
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
