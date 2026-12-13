//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use notificaciones::api::EventosPg;
use nucleo::Reloj;
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;
use trabajos::api::TrabajosPg;

use crate::api::Cifrador;
use crate::aplicacion::CasosDeUso;
use crate::http;
use crate::infraestructura::postgres::DropiPg;

#[derive(Debug, Clone)]
pub struct ModuloDropi {
    casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
}

impl ModuloDropi {
    /// `cifrador`: las claves de los tokens (ADR 0009); `reloj`: el de la plataforma.
    pub fn nuevo(pool: PgPool, cifrador: Arc<Cifrador>, reloj: Arc<dyn Reloj>) -> Self {
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                repositorio: Arc::new(DropiPg),
                cifrado: cifrador,
                trabajos: Arc::new(TrabajosPg),
                auditoria: Arc::new(AuditoriaPg),
                eventos: Arc::new(EventosPg),
                reloj,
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
