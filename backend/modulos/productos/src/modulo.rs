//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use notificaciones::api::EventosPg;
use nucleo::RelojSistema;
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;

use crate::aplicacion::CasosDeUso;
use crate::aplicacion::puertos::AlCatalogarProducto;
use crate::http;
use crate::infraestructura::postgres::ProductosPg;

#[derive(Debug, Clone)]
pub struct ModuloProductos {
    casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
}

impl ModuloProductos {
    /// `al_catalogar`: lo que hacen otros módulos al crear o editar un producto (lo conecta `app`).
    pub fn nuevo(pool: PgPool, al_catalogar: Arc<dyn AlCatalogarProducto<UnidadDeTrabajo>>) -> Self {
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                repositorio: Arc::new(ProductosPg),
                auditoria: Arc::new(AuditoriaPg),
                eventos: Arc::new(EventosPg),
                reloj: Arc::new(RelojSistema),
                al_catalogar,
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
