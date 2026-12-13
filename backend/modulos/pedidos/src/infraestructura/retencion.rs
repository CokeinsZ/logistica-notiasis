//! Retención de 3 meses (docs/politica-de-datos.md): los pedidos que se borran y la fecha hasta la que ya se borró,
//! que la sincronización respeta. Lo usa `api.rs`, en la transacción de quien llama (`notiasis borrar-pedidos-viejos`).
//!
//! Un candado de la empresa ordena el borrado con la sincronización: cada registro toma el compartido y el borrado,
//! el exclusivo. Así el borrado espera a que terminen las páginas en curso, y una página que llega mientras se borra
//! espera y ve la fecha nueva (sin él, un pedido viejo que cambia de estado podría volver con su cliente).

use jiff::civil::Date;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::ParaBorrar;

/// Toma el candado compartido de la retención y dice hasta qué día de creación se borraron los pedidos de la empresa,
/// si alguna vez se borraron.
pub(crate) async fn borrados_hasta_para_registrar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Option<Date>, ErrorPersistencia> {
    sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended('pedidos.retencion', $1))")
        .bind(empresa.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    borrados_hasta(c, empresa).await
}

pub(crate) async fn borrados_hasta(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Option<Date>, ErrorPersistencia> {
    let fecha: Option<jiff_sqlx::Date> =
        sqlx::query_scalar("SELECT borrados_hasta FROM pedidos.retencion WHERE empresa_id = $1")
            .bind(empresa.valor())
            .fetch_optional(c.conexion())
            .await
            .map_err(a_error_persistencia)?;
    Ok(fecha.map(jiff_sqlx::Date::to_jiff))
}

pub(crate) async fn para_borrar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    hasta: Date,
) -> Result<ParaBorrar, ErrorPersistencia> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('pedidos.retencion', $1))")
        .bind(empresa.valor())
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    let filas: Vec<(i64, bool, bool, Option<jiff_sqlx::Date>)> = sqlx::query_as(
        "SELECT id, retirado_en IS NOT NULL, \
                grupo IN ('pendiente_confirmacion', 'por_despachar', 'en_camino', 'en_oficina', 'novedad'), \
                fecha_creacion \
         FROM pedidos.pedido WHERE empresa_id = $1 AND fecha_creacion <= $2 \
         ORDER BY id FOR UPDATE",
    )
    .bind(empresa.valor())
    .bind(hasta.to_sqlx())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let contar = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    Ok(ParaBorrar {
        retirados: contar(filas.iter().filter(|f| f.1).count()),
        en_curso: contar(filas.iter().filter(|f| !f.1 && f.2).count()),
        desde: filas
            .iter()
            .filter_map(|f| f.3)
            .map(jiff_sqlx::Date::to_jiff)
            .min(),
        ids: filas.into_iter().map(|f| f.0).collect(),
    })
}

pub(crate) async fn borrar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    hasta: Date,
    ids: &[i64],
) -> Result<Vec<i64>, ErrorPersistencia> {
    sqlx::query("DELETE FROM pedidos.historial_estado WHERE empresa_id = $1 AND pedido_id = ANY($2)")
        .bind(empresa.valor())
        .bind(ids)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    // Las líneas se van con su pedido (ON DELETE CASCADE).
    let mut clientes: Vec<i64> = sqlx::query_scalar::<_, Option<i64>>(
        "DELETE FROM pedidos.pedido WHERE empresa_id = $1 AND id = ANY($2) RETURNING cliente_id",
    )
    .bind(empresa.valor())
    .bind(ids)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .into_iter()
    .flatten()
    .collect();
    clientes.sort_unstable();
    clientes.dedup();
    // En otra consulta: la de arriba todavía vería los pedidos que acaba de borrar.
    let sin_pedidos: Vec<i64> = sqlx::query_scalar(
        "SELECT c.id FROM unnest($2::bigint[]) AS c (id) \
         WHERE NOT EXISTS (SELECT 1 FROM pedidos.pedido p WHERE p.empresa_id = $1 AND p.cliente_id = c.id) \
         ORDER BY c.id",
    )
    .bind(empresa.valor())
    .bind(&clientes)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    sqlx::query(
        "INSERT INTO pedidos.retencion (empresa_id, borrados_hasta) VALUES ($1, $2) \
         ON CONFLICT (empresa_id) DO UPDATE \
         SET borrados_hasta = greatest(pedidos.retencion.borrados_hasta, EXCLUDED.borrados_hasta), borrado_en = now()",
    )
    .bind(empresa.valor())
    .bind(hasta.to_sqlx())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(sin_pedidos)
}
