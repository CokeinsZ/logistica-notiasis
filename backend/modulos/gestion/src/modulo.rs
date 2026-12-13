//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use notificaciones::api::EventosPg;
use nucleo::RelojSistema;
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;

use crate::api::Equipo;
use crate::aplicacion::CasosDeUso;
use crate::http::{self, Estado};
use crate::infraestructura::asignacion::AsignacionPg;
use crate::infraestructura::comprobantes::ComprobantesDeArchivos;
use crate::infraestructura::otros_modulos::OtrosModulosPg;
use crate::infraestructura::postgres::GestionPg;
use crate::infraestructura::seguimiento::SeguimientoPg;

#[derive(Debug, Clone)]
pub struct ModuloGestion {
    casos: Estado,
}

impl ModuloGestion {
    /// `equipo`: las personas de la empresa (lo implementa `app` con `empresas`). `comprobantes`: los enlaces
    /// firmados de `archivos`.
    pub fn nuevo(
        pool: PgPool,
        equipo: Arc<dyn Equipo<UnidadDeTrabajo>>,
        comprobantes: archivos::api::Enlaces,
    ) -> Self {
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                repositorio: Arc::new(GestionPg),
                asignaciones: Arc::new(AsignacionPg),
                seguimientos: Arc::new(SeguimientoPg),
                otros: Arc::new(OtrosModulosPg),
                equipo,
                comprobantes: Arc::new(ComprobantesDeArchivos(comprobantes)),
                auditoria: Arc::new(AuditoriaPg),
                eventos: Arc::new(EventosPg),
                reloj: Arc::new(RelojSistema),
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
