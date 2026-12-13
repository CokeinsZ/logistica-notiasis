//! Construcción del módulo: la base, la carpeta de los archivos y la clave de las firmas.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use nucleo::RelojSistema;
use plataforma::base_datos::TransaccionesPg;
use sqlx::PgPool;

use crate::api::Enlaces;
use crate::aplicacion::CasosDeUso;
use crate::aplicacion::puertos::Firmas;
use crate::dominio::TAMANO_MAXIMO;
use crate::http::{self, Estado};
use crate::infraestructura::disco::Disco;
use crate::infraestructura::firmas::FirmasHmac;
use crate::infraestructura::postgres::ArchivosPg;

#[derive(Debug, Clone)]
pub struct ModuloArchivos {
    casos: Estado,
    firmas: Arc<dyn Firmas>,
}

impl ModuloArchivos {
    /// `carpeta`: donde van los archivos (`NOTIASIS_DIRECTORIO_ARCHIVOS`). `secreto`: los 32 bytes de
    /// `NOTIASIS_CLAVE_CIFRADO`, de los que se deriva la clave de las firmas.
    pub fn nuevo(pool: PgPool, carpeta: PathBuf, secreto: &[u8]) -> Self {
        let firmas: Arc<dyn Firmas> = Arc::new(FirmasHmac::nuevas(secreto));
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                repositorio: Arc::new(ArchivosPg),
                almacen: Arc::new(Disco::en(carpeta)),
                firmas: firmas.clone(),
                reloj: Arc::new(RelojSistema),
            }),
            firmas,
        }
    }

    /// Para que otro módulo (`gestion`) muestre archivos con enlaces firmados.
    pub fn enlaces(&self) -> Enlaces {
        Enlaces {
            firmas: self.firmas.clone(),
        }
    }

    /// Rutas del módulo, relativas a `/api/v1`. Los cuerpos llegan hasta 10 MB.
    pub fn rutas(&self) -> Router {
        Router::from(http::enrutador().with_state(self.casos.clone()))
            .layer(DefaultBodyLimit::max(TAMANO_MAXIMO))
    }

    /// Especificación OpenAPI de las rutas del módulo (relativas a `/api/v1`).
    pub fn documentacion() -> utoipa::openapi::OpenApi {
        http::enrutador().into_openapi()
    }
}
