//! Construcción del módulo: avisos, cambios en vivo y la API para los demás módulos.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use nucleo::RelojSistema;
use plataforma::base_datos::TransaccionesPg;
use sqlx::PgPool;

use crate::aplicacion::CasosDeUso;
use crate::http::{self, Estado};
use crate::infraestructura::oyente::CentralDeEventos;
use crate::infraestructura::plantillas::PlantillasPg;
use crate::infraestructura::postgres::{AvisosPg, EventosPg};

#[derive(Debug, Clone)]
pub struct ModuloNotificaciones {
    estado: Estado,
}

impl ModuloNotificaciones {
    /// `central`: la de [`CentralDeEventos::iniciar`] en la API (una por proceso).
    pub fn nuevo(pool: PgPool, central: CentralDeEventos) -> Self {
        Self {
            estado: Estado {
                casos: Arc::new(CasosDeUso {
                    transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                    avisos: Arc::new(AvisosPg),
                    plantillas: Arc::new(PlantillasPg),
                    auditoria: Arc::new(AuditoriaPg),
                    eventos: Arc::new(EventosPg),
                    reloj: Arc::new(RelojSistema),
                }),
                central,
            },
        }
    }

    /// OPS-04 · Borra los avisos leídos hace más de 90 días.
    pub async fn mantenimiento(pool: &PgPool) -> Result<u64, nucleo::ErrorPersistencia> {
        crate::infraestructura::postgres::limpiar(pool).await
    }

    /// Rutas del módulo, relativas a `/api/v1`.
    pub fn rutas(&self) -> Router {
        http::enrutador().with_state(self.estado.clone()).into()
    }

    /// Especificación OpenAPI de las rutas del módulo (relativas a `/api/v1`).
    pub fn documentacion() -> utoipa::openapi::OpenApi {
        http::enrutador().into_openapi()
    }
}
