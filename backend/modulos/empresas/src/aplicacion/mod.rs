//! Casos de uso de `empresas`. Dependen de puertos (traits), nunca de SQLx ni de Axum.

mod acceso;
mod empresa;
mod equipo;
pub(crate) mod errores;
mod invitaciones;
mod pausas;
mod perfiles;
mod plataforma;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;

use std::fmt;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::ActorDeEmpresa;
use identidad::api::Cuentas;
use notificaciones::api::{Avisos, Evento, Eventos};
use nucleo::{IdEmpresa, Reloj, Transacciones};

pub use self::acceso::AccesoAEmpresa;
pub use self::errores::ErrorEmpresas;
pub(crate) use self::invitaciones::PersonaNueva;
pub(crate) use self::pausas::PausasDeLaEmpresa;
pub(crate) use self::plataforma::{CambioDeEstado, DatosEmpresaNueva, Propietario};
use self::puertos::{AlCrearEmpresa, RepositorioEmpresas};

/// Tipos de entrada y salida del equipo y los perfiles (los usa la capa HTTP).
pub(crate) mod equipo_dto {
    pub(crate) use super::equipo::{AccionMiembro, CambiosMiembro, MiembroDetalle, NuevosPermisos};
    pub(crate) use super::perfiles::DatosPerfil;
}

pub(crate) const MODULO: &str = "empresas";

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) repositorio: Arc<dyn RepositorioEmpresas<C>>,
    pub(crate) cuentas: Arc<dyn Cuentas<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) avisos: Arc<dyn Avisos<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
    pub(crate) al_crear: Arc<dyn AlCrearEmpresa<C>>,
    pub(crate) reloj: Arc<dyn Reloj>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

impl<C: Send> CasosDeUso<C> {
    pub(crate) fn exigir_administrador(actor: &ActorDeEmpresa) -> Result<(), ErrorEmpresas> {
        if actor.es_administrador() {
            Ok(())
        } else {
            Err(ErrorEmpresas::SinPermiso)
        }
    }

    pub(crate) async fn auditar(
        &self,
        contexto: &mut C,
        entrada: EntradaAuditoria,
    ) -> Result<(), ErrorEmpresas> {
        Ok(self.auditoria.registrar(contexto, entrada).await?)
    }

    /// Las pantallas abiertas de la empresa (o de la superadministración, sin empresa) recargan `tema`.
    pub(crate) async fn avisar_cambio(
        &self,
        contexto: &mut C,
        empresa: Option<IdEmpresa>,
        tema: &'static str,
    ) -> Result<(), ErrorEmpresas> {
        Ok(self
            .eventos
            .publicar(
                contexto,
                Evento {
                    empresa: empresa.map(IdEmpresa::valor),
                    tema,
                },
            )
            .await?)
    }
}

/// Recorta un nombre de persona a lo que cabe en el nombre visible (60).
pub(crate) fn recortar_nombre(nombre: &str) -> String {
    nombre.chars().take(60).collect::<String>().trim().to_owned()
}
