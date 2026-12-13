//! [`AjustesDeLaEmpresa`] con la API de `configuracion`, en la misma transacción: este módulo no lee sus tablas.

use async_trait::async_trait;
use jiff::tz::TimeZone;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::UnidadDeTrabajo;

use crate::aplicacion::puertos::AjustesDeLaEmpresa;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct AjustesPg;

#[async_trait]
impl AjustesDeLaEmpresa<UnidadDeTrabajo> for AjustesPg {
    async fn zona(&self, c: &mut UnidadDeTrabajo, empresa: IdEmpresa) -> Result<TimeZone, ErrorPersistencia> {
        configuracion::api::zona_horaria(c, empresa).await
    }
}
