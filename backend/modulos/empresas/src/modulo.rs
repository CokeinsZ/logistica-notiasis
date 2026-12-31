//! Construcción del módulo: recibe sus dependencias y entrega rutas, documentación y la API de
//! acceso que usa el *middleware* de `app`.

use std::sync::Arc;

use auditoria::api::AuditoriaPg;
use axum::Router;
use contratos::acceso::SesionActiva;
use identidad::api::{Cuentas, EnlaceGenerado};
use notificaciones::api::{AvisosPg, EventosPg};
use nucleo::{IdEmpresa, Reloj, RelojSistema};
use plataforma::base_datos::{TransaccionesPg, UnidadDeTrabajo};
use sqlx::PgPool;

use crate::aplicacion::puertos::AlCrearEmpresa;
use crate::aplicacion::{AccesoAEmpresa, CasosDeUso, DatosEmpresaNueva, ErrorEmpresas, Propietario};
use crate::http;
use crate::infraestructura::postgres::EmpresasPg;

#[derive(Debug, Clone)]
pub struct ModuloEmpresas {
    casos: Arc<CasosDeUso<UnidadDeTrabajo>>,
}

impl ModuloEmpresas {
    /// `cuentas`: la API de `identidad` (`ModuloIdentidad::cuentas`). `al_crear`: lo que hacen los
    /// demás módulos al crearse una empresa (lo conecta `app`).
    pub fn nuevo(
        pool: PgPool,
        cuentas: Arc<dyn Cuentas<UnidadDeTrabajo>>,
        al_crear: Arc<dyn AlCrearEmpresa<UnidadDeTrabajo>>,
    ) -> Self {
        Self::con_reloj(pool, cuentas, al_crear, Arc::new(RelojSistema))
    }

    pub fn con_reloj(
        pool: PgPool,
        cuentas: Arc<dyn Cuentas<UnidadDeTrabajo>>,
        al_crear: Arc<dyn AlCrearEmpresa<UnidadDeTrabajo>>,
        reloj: Arc<dyn Reloj>,
    ) -> Self {
        Self {
            casos: Arc::new(CasosDeUso {
                transacciones: Arc::new(TransaccionesPg::nuevas(pool)),
                repositorio: Arc::new(EmpresasPg),
                cuentas,
                auditoria: Arc::new(AuditoriaPg),
                avisos: Arc::new(AvisosPg),
                eventos: Arc::new(EventosPg),
                al_crear,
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

    /// El actor de la persona en la empresa, o si está en una pausa activa (lo usa el *middleware* de acceso de
    /// `app`).
    pub async fn resolver_actor(
        &self,
        sesion: &SesionActiva,
        empresa: IdEmpresa,
    ) -> Result<AccesoAEmpresa, ErrorEmpresas> {
        self.casos.resolver_actor(sesion, empresa).await
    }

    /// EMP-21 · A qué hora vuelve la persona, si una pausa activa la deja sin ninguna empresa donde trabajar (lo
    /// usa el *middleware* de acceso de `app` para cerrarle la sesión).
    pub async fn fuera_por_pausa(&self, sesion: &SesionActiva) -> Result<Option<String>, ErrorEmpresas> {
        self.casos.fuera_por_pausa(sesion).await
    }

    /// EMP-01 · `notiasis crear-empresa`: empresa activa con su propietario. Si el usuario no existe, se
    /// crea su cuenta y se devuelve su enlace de activación.
    pub async fn crear_desde_consola(
        &self,
        nombre: &str,
        nit: Option<&str>,
        usuario_propietario: &str,
        nombre_propietario: Option<&str>,
    ) -> Result<(IdEmpresa, Option<EnlaceGenerado>), ErrorEmpresas> {
        let propietario = match nombre_propietario {
            Some(nombre) => Propietario::Nuevo {
                usuario: usuario_propietario.into(),
                nombre: nombre.into(),
            },
            None => Propietario::Existente {
                usuario: usuario_propietario.into(),
            },
        };
        self.casos
            .crear_empresa(
                None,
                DatosEmpresaNueva {
                    nombre: nombre.into(),
                    nit: nit.map(str::to_owned),
                    propietario,
                    con_ejemplos: true,
                },
                None,
            )
            .await
    }
}
