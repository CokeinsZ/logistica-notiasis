//! Construcción del módulo: recibe sus dependencias y entrega rutas, documentación y la API que
//! usan `app` (resolver sesiones) y `empresas` (cuentas).

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use contratos::acceso::SesionActiva;
use nucleo::{Reloj, RelojSistema};
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use plataforma::limitador::Limitador;
use sqlx::PgPool;

use crate::api::{Cuentas, EnlaceGenerado, ErrorIdentidad};
use crate::aplicacion::CasosDeUso;
use crate::dominio::{MAXIMO_FALLOS_POR_IP, VENTANA_FALLOS_POR_IP};
use crate::http;
use crate::infraestructura::postgres::IdentidadPg;

#[derive(Debug, Clone)]
pub struct ModuloIdentidad {
    casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
}

impl ModuloIdentidad {
    pub fn nuevo(pool: PgPool) -> Self {
        Self::con_reloj(pool, Arc::new(RelojSistema))
    }

    pub fn con_reloj(pool: PgPool, reloj: Arc<dyn Reloj>) -> Self {
        let repositorio = Arc::new(IdentidadPg);
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                cuentas: repositorio.clone(),
                sesiones: repositorio.clone(),
                enlaces: repositorio,
                auditoria: Arc::new(AuditoriaPg),
                reloj,
                intentos_ip: Arc::new(Limitador::nuevo(MAXIMO_FALLOS_POR_IP, VENTANA_FALLOS_POR_IP)),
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

    /// Resuelve el token de la cookie (lo usa el *middleware* de acceso de `app`).
    pub async fn resolver_sesion(&self, token: &str) -> Result<Option<SesionActiva>, ErrorIdentidad> {
        self.casos.resolver_sesion(token).await
    }

    /// Cierra la sesión de la cookie (el *middleware* de `app`, cuando empieza una pausa activa: EMP-21).
    pub async fn cerrar_sesion(&self, token: &str) -> Result<(), ErrorIdentidad> {
        self.casos.cerrar_sesion(token).await
    }

    /// Cuentas para otros módulos (dentro de su transacción).
    pub fn cuentas(&self) -> Arc<dyn Cuentas<UnidadDeTrabajo>> {
        self.casos.clone()
    }

    /// OPS-04 · Borra las sesiones y los enlaces vencidos o revocados hace más de 30 días.
    pub async fn mantenimiento(pool: &PgPool) -> Result<u64, nucleo::ErrorPersistencia> {
        crate::infraestructura::postgres::limpiar(pool).await
    }

    /// Soporte · `notiasis enlace-acceso`: enlace de activación o restablecimiento para cualquier cuenta.
    pub async fn enlace_de_acceso(&self, usuario: &str) -> Result<EnlaceGenerado, ErrorIdentidad> {
        self.casos.enlace_desde_consola(usuario).await
    }

    /// IDN-09 · `notiasis crear-superadministrador`.
    pub async fn crear_superadministrador(
        &self,
        usuario: &str,
        nombre: &str,
    ) -> Result<Option<EnlaceGenerado>, ErrorIdentidad> {
        Ok(self.casos.crear_superadministrador(usuario, nombre).await?.1)
    }
}
