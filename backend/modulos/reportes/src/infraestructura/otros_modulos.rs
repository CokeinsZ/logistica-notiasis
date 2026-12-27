//! Lo que se necesita de otros módulos, por sus API y en la misma transacción (este módulo no lee sus tablas):
//! [`AjustesDeLaEmpresa`] con `configuracion` y el proveedor de un producto con `productos` (LOG-08).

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

/// LOG-08 · El proveedor del producto del catálogo con ese ID en el origen: el catálogo que tienen sus líneas
/// (`pedidos.v_linea`) y su ficha en `productos`.
pub(crate) async fn proveedor(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    producto_id_externo: i64,
    hoy: jiff::civil::Date,
) -> Result<Option<String>, ErrorPersistencia> {
    let catalogo: Option<i64> = sqlx::query_scalar(
        "SELECT producto_id FROM pedidos.v_linea \
         WHERE empresa_id = $1 AND producto_id_externo = $2 AND producto_id IS NOT NULL \
         ORDER BY fecha_creacion DESC LIMIT 1",
    )
    .bind(empresa.valor())
    .bind(producto_id_externo)
    .fetch_optional(c.conexion())
    .await
    .map_err(plataforma::base_datos::a_error_persistencia)?;
    let Some(id) = catalogo else {
        return Ok(None);
    };
    Ok(productos::api::fichas(c, empresa, &[id], hoy)
        .await?
        .into_iter()
        .next()
        .and_then(|f| f.proveedor))
}
