//! Puertos del módulo.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa, IdUsuario};

use crate::dominio::plantilla::DatosPlantilla;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AvisoLeido {
    pub(crate) id: i64,
    pub(crate) empresa_id: Option<i64>,
    pub(crate) tipo: String,
    pub(crate) titulo: String,
    pub(crate) detalle: Option<String>,
    pub(crate) enlace: Option<String>,
    pub(crate) creado_en: Timestamp,
    pub(crate) leido: bool,
}

#[async_trait]
pub(crate) trait RepositorioAvisos<C: Send>: Send + Sync + fmt::Debug {
    /// Avisos de la persona: los de plataforma y, si se indica, los de esa empresa.
    async fn de(
        &self,
        contexto: &mut C,
        usuario: IdUsuario,
        empresa: Option<i64>,
    ) -> Result<Vec<AvisoLeido>, ErrorPersistencia>;
    async fn marcar_leido(
        &self,
        contexto: &mut C,
        usuario: IdUsuario,
        aviso: i64,
        ahora: Timestamp,
    ) -> Result<bool, ErrorPersistencia>;
}

/// Una plantilla de WhatsApp guardada (NOT-01).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plantilla {
    pub(crate) id: i64,
    pub(crate) datos: DatosPlantilla,
    pub(crate) version: i32,
    pub(crate) actualizado_en: Timestamp,
}

#[async_trait]
pub(crate) trait RepositorioPlantillas<C: Send>: Send + Sync + fmt::Debug {
    /// Las de la empresa por orden y nombre; con `solo_activas`, sin las desactivadas.
    async fn lista(
        &self,
        contexto: &mut C,
        empresa: IdEmpresa,
        solo_activas: bool,
    ) -> Result<Vec<Plantilla>, ErrorPersistencia>;

    async fn obtener(
        &self,
        contexto: &mut C,
        empresa: IdEmpresa,
        id: i64,
    ) -> Result<Option<Plantilla>, ErrorPersistencia>;

    async fn contar(&self, contexto: &mut C, empresa: IdEmpresa) -> Result<u32, ErrorPersistencia>;

    async fn crear(
        &self,
        contexto: &mut C,
        empresa: IdEmpresa,
        datos: &DatosPlantilla,
        por: IdUsuario,
    ) -> Result<Plantilla, ErrorPersistencia>;

    /// Guarda si la versión es la leída. `None` si no (o si no existe).
    async fn editar(
        &self,
        contexto: &mut C,
        empresa: IdEmpresa,
        id: i64,
        version: i32,
        datos: &DatosPlantilla,
        por: IdUsuario,
    ) -> Result<Option<Plantilla>, ErrorPersistencia>;

    /// `false` si no existe.
    async fn borrar(&self, contexto: &mut C, empresa: IdEmpresa, id: i64) -> Result<bool, ErrorPersistencia>;
}
