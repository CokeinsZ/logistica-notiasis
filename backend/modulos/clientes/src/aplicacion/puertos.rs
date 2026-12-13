//! Puertos: lo que el módulo necesita del exterior, como traits genéricos en el contexto
//! transaccional `C`. Los implementan `infraestructura` (PostgreSQL) y los dobles de las pruebas.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::marca::DatosMarca;

/// CLI-04 · Una marca vigente de un cliente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Marca {
    pub(crate) id: i64,
    pub(crate) cliente: i64,
    pub(crate) datos: DatosMarca,
    pub(crate) creada_por: IdUsuario,
    pub(crate) creada_en: Timestamp,
}

#[async_trait]
pub(crate) trait Marcas<C: Send>: Send + Sync + fmt::Debug {
    /// Si el cliente es de la empresa.
    async fn existe(&self, c: &mut C, empresa: IdEmpresa, cliente: i64) -> Result<bool, ErrorPersistencia>;

    /// Las vigentes de unos clientes, por cliente y en el orden de los tipos.
    async fn vigentes(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        clientes: &[i64],
    ) -> Result<Vec<Marca>, ErrorPersistencia>;

    /// Una vigente de la empresa.
    async fn marca(&self, c: &mut C, empresa: IdEmpresa, id: i64)
    -> Result<Option<Marca>, ErrorPersistencia>;

    /// Una vigente por cliente y tipo: si ya la tiene, `Duplicado` de `marca_vigente_uk`.
    async fn marcar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        cliente: i64,
        datos: &DatosMarca,
        por: IdUsuario,
    ) -> Result<Marca, ErrorPersistencia>;

    /// La quita (queda quién y cuándo). `false` si ya no estaba vigente.
    async fn retirar(
        &self,
        c: &mut C,
        empresa: IdEmpresa,
        id: i64,
        por: IdUsuario,
    ) -> Result<bool, ErrorPersistencia>;
}
