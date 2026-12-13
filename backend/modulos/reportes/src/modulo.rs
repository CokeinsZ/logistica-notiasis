//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use std::sync::Arc;

use axum::Router;
use nucleo::RelojSistema;
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;

use crate::api::Equipo;
use crate::aplicacion::CasosDeUso;
use crate::http::{self, Estado};
use crate::infraestructura::otros_modulos::AjustesPg;
use crate::infraestructura::postgres::ReportesPg;

#[derive(Debug, Clone)]
pub struct ModuloReportes {
    casos: Estado,
}

impl ModuloReportes {
    /// `equipo`: las personas de la empresa (lo implementa `app` con `empresas`).
    pub fn nuevo(pool: PgPool, equipo: Arc<dyn Equipo<UnidadDeTrabajo>>) -> Self {
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                repositorio: Arc::new(ReportesPg),
                ajustes: Arc::new(AjustesPg),
                equipo,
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
