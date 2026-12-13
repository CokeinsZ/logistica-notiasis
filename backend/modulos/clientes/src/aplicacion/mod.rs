//! Casos de uso de `clientes`. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//!
//! - `marcas`: las marcas de un cliente (CLI-04), que la gestión muestra como alerta (GES-14).

pub(crate) mod errores;
mod marcas;
#[cfg(test)]
mod pruebas;
pub(crate) mod puertos;

use std::fmt;
use std::sync::Arc;

use auditoria::api::{Auditar, EntradaAuditoria};
use contratos::acceso::{ActorDeEmpresa, Permiso};
use notificaciones::api::{Evento, Eventos};
use nucleo::{IdEmpresa, Transacciones};

pub(crate) use self::errores::ErrorClientes;
use self::puertos::Marcas;
use crate::api::Equipo;

pub(crate) const MODULO: &str = "clientes";

/// Tema de los cambios en vivo: las pantallas abiertas de la empresa recargan las marcas y las alertas.
pub(crate) const TEMA: &str = "clientes";

/// Todos los casos de uso del módulo, ya conectados. Genérico en el contexto transaccional `C`:
/// PostgreSQL en producción, `()` en las pruebas con dobles en memoria.
pub(crate) struct CasosDeUso<C: Send> {
    pub(crate) transacciones: Arc<dyn Transacciones<C>>,
    pub(crate) marcas: Arc<dyn Marcas<C>>,
    pub(crate) equipo: Arc<dyn Equipo<C>>,
    pub(crate) auditoria: Arc<dyn Auditar<C>>,
    pub(crate) eventos: Arc<dyn Eventos<C>>,
}

impl<C: Send> fmt::Debug for CasosDeUso<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CasosDeUso").finish_non_exhaustive()
    }
}

impl<C: Send> CasosDeUso<C> {
    /// Ver las marcas: los datos del cliente son de quien gestiona pedidos o tiene `ver_clientes`.
    fn exigir_ver(actor: &ActorDeEmpresa) -> Result<(), ErrorClientes> {
        if actor.puede(Permiso::GestionarPedidos) || actor.puede(Permiso::VerClientes) {
            Ok(())
        } else {
            Err(ErrorClientes::SinPermiso)
        }
    }

    /// Marcar pide `gestionar_pedidos` (el administrador lo tiene).
    fn exigir_gestion(actor: &ActorDeEmpresa) -> Result<(), ErrorClientes> {
        if actor.puede(Permiso::GestionarPedidos) {
            Ok(())
        } else {
            Err(ErrorClientes::SinPermiso)
        }
    }

    async fn auditar(&self, c: &mut C, entrada: EntradaAuditoria) -> Result<(), ErrorClientes> {
        Ok(self.auditoria.registrar(c, entrada).await?)
    }

    async fn avisar_cambio(&self, c: &mut C, empresa: IdEmpresa) -> Result<(), ErrorClientes> {
        let evento = Evento {
            empresa: Some(empresa.valor()),
            tema: TEMA,
        };
        Ok(self.eventos.publicar(c, evento).await?)
    }
}
