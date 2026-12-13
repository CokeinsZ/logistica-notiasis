//! Puertos del módulo.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa};
use serde_json::Value;

use crate::dominio::EntradaAuditoria;

/// Registrar una acción dentro de la transacción del caso de uso que la hace. Lo usan todos los
/// módulos (por `auditoria::api`).
#[async_trait]
pub trait Auditar<C: Send>: Send + Sync + fmt::Debug {
    async fn registrar(&self, contexto: &mut C, entrada: EntradaAuditoria) -> Result<(), ErrorPersistencia>;
}

/// Qué registros listar (paginación por cursor: los de id menor a `antes_de`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Filtro {
    pub(crate) empresa: Option<IdEmpresa>,
    /// Solo los que no son de ninguna empresa (accesos, altas).
    pub(crate) solo_plataforma: bool,
    pub(crate) antes_de: Option<i64>,
    pub(crate) limite: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RegistroLeido {
    pub(crate) id: i64,
    pub(crate) empresa_id: Option<i64>,
    pub(crate) ocurrido_en: Timestamp,
    pub(crate) usuario_id: Option<i64>,
    pub(crate) modulo: String,
    pub(crate) accion: String,
    pub(crate) entidad: String,
    pub(crate) entidad_id: String,
    pub(crate) antes: Option<Value>,
    pub(crate) despues: Option<Value>,
    pub(crate) ip: Option<String>,
}

#[async_trait]
pub(crate) trait LecturaAuditoria<C: Send>: Send + Sync + fmt::Debug {
    async fn listar(&self, contexto: &mut C, filtro: Filtro)
    -> Result<Vec<RegistroLeido>, ErrorPersistencia>;
}
