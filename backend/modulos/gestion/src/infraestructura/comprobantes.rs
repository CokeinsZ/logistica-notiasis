//! [`Comprobantes`] con la API de `archivos`: el tipo, el nombre y un enlace firmado que vence.

use async_trait::async_trait;
use jiff::Timestamp;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::UnidadDeTrabajo;

use crate::aplicacion::puertos::{Comprobante, Comprobantes};

#[derive(Debug, Clone)]
pub(crate) struct ComprobantesDeArchivos(pub(crate) archivos::api::Enlaces);

#[async_trait]
impl Comprobantes<UnidadDeTrabajo> for ComprobantesDeArchivos {
    async fn ver(
        &self,
        c: &mut UnidadDeTrabajo,
        empresa: IdEmpresa,
        archivo: i64,
        ahora: Timestamp,
    ) -> Result<Option<Comprobante>, ErrorPersistencia> {
        Ok(self
            .0
            .ver(c, empresa, archivo, ahora)
            .await?
            .map(|a| Comprobante {
                tipo: a.tipo.to_owned(),
                nombre: a.nombre,
                url: a.url,
            }))
    }
}
