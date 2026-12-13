//! Retención de 3 meses (docs/politica-de-datos.md): lo de gestión de los pedidos que se borran. Lo usa `api.rs`, en
//! la transacción de `notiasis borrar-pedidos-viejos`, antes de que `pedidos` borre los pedidos.

use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::GestionBorrada;

/// Ejecuta un `DELETE … WHERE empresa_id = $1 AND pedido_id = ANY($2)` y dice cuántas filas borró.
async fn borrar_de(
    c: &mut UnidadDeTrabajo,
    consulta: &'static str,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<u64, ErrorPersistencia> {
    Ok(sqlx::query(consulta)
        .bind(empresa.valor())
        .bind(pedidos)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected())
}

pub(crate) async fn borrar_de_pedidos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<GestionBorrada, ErrorPersistencia> {
    borrar_de(
        c,
        "DELETE FROM gestion.asignacion WHERE empresa_id = $1 AND pedido_id = ANY($2)",
        empresa,
        pedidos,
    )
    .await?;
    // Las atribuciones apuntan a las gestiones; las etiquetas de las notas se van con ellas (ON DELETE CASCADE).
    borrar_de(
        c,
        "DELETE FROM gestion.atribucion WHERE empresa_id = $1 AND pedido_id = ANY($2)",
        empresa,
        pedidos,
    )
    .await?;
    let notas = borrar_de(
        c,
        "DELETE FROM gestion.nota WHERE empresa_id = $1 AND pedido_id = ANY($2)",
        empresa,
        pedidos,
    )
    .await?;
    let anticipos: Vec<Option<i64>> = sqlx::query_scalar(
        "DELETE FROM gestion.anticipo WHERE empresa_id = $1 AND pedido_id = ANY($2) RETURNING comprobante_id",
    )
    .bind(empresa.valor())
    .bind(pedidos)
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    let gestiones = borrar_de(
        c,
        "DELETE FROM gestion.gestion WHERE empresa_id = $1 AND pedido_id = ANY($2)",
        empresa,
        pedidos,
    )
    .await?;
    let mut comprobantes: Vec<i64> = anticipos.iter().flatten().copied().collect();
    comprobantes.sort_unstable();
    comprobantes.dedup();
    Ok(GestionBorrada {
        gestiones,
        notas,
        anticipos: u64::try_from(anticipos.len()).unwrap_or(u64::MAX),
        comprobantes,
    })
}

pub(crate) async fn comprobantes_en_uso(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
) -> Result<Vec<i64>, ErrorPersistencia> {
    sqlx::query_scalar(
        "SELECT DISTINCT comprobante_id FROM gestion.anticipo \
         WHERE empresa_id = $1 AND comprobante_id IS NOT NULL ORDER BY comprobante_id",
    )
    .bind(empresa.valor())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}
