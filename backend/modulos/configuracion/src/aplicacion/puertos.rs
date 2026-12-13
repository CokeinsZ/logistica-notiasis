//! Puertos del módulo.

use std::fmt;

use async_trait::async_trait;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::Ajustes;

/// Ajustes con su versión (concurrencia optimista; 0 = nunca guardados).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AjustesGuardados {
    pub(crate) ajustes: Ajustes,
    pub(crate) version: i32,
}

#[async_trait]
pub(crate) trait RepositorioAjustes<C: Send>: Send + Sync + fmt::Debug {
    async fn obtener(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
    ) -> Result<Option<AjustesGuardados>, ErrorPersistencia>;
    /// Guarda si la versión coincide (o crea la fila si es 0). `None`: otra persona los cambió.
    async fn guardar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        ajustes: &Ajustes,
        version: i32,
        por: IdUsuario,
    ) -> Result<Option<AjustesGuardados>, ErrorPersistencia>;
}
