//! DIN-01 a DIN-03 · El dinero de los pedidos: qué pedidos necesitan que se pida su detalle al origen (la ganancia
//! exacta y el costo del día del pedido) y lo que llega con él. Lo usa `dropi` desde `api.rs`, en su transacción.
//!
//! Un pedido necesita su detalle si avanzó (ni pendiente ni cancelado: de esos no se mueve dinero) y nunca se pidió,
//! o si terminó (entregado, devuelto o perdido) en un grupo distinto del que tenía cuando se pidió: al terminar quedan
//! fijos su flete y su ganancia. También (NOV-01, fase 12) si pasó por novedad y su detalle no trajo el historial de
//! novedades (los que se pidieron en la fase 11): se vuelve a pedir una vez. Van primero los terminados y, entre
//! iguales, los más nuevos.

use std::collections::HashSet;

use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use serde::Serialize;

use crate::api::PedidoRecibido;

/// Los pedidos de la fuente que necesitan su detalle (la condición de arriba), como SQL: `p` es `pedidos.pedido` y `d`
/// su fila de `pedidos.dinero`.
const NECESITA_DETALLE: &str = "p.retirado_en IS NULL \
     AND p.grupo NOT IN ('pendiente_confirmacion', 'cancelado') \
     AND (d.pedido_id IS NULL \
          OR (p.grupo IN ('entregado', 'devolucion', 'indemnizado_perdido') AND d.detalle_grupo <> p.grupo) \
          OR (NOT d.novedades_leidas \
              AND (p.novedad IS NOT NULL OR EXISTS (SELECT 1 FROM pedidos.novedad n WHERE n.pedido_id = p.id))))";

/// Hasta `limite` pedidos de la fuente que necesitan su detalle, por su número en el origen.
pub(crate) async fn sin_detalle(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    limite: u32,
) -> Result<Vec<i64>, ErrorPersistencia> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT p.id_externo FROM pedidos.pedido p \
         LEFT JOIN pedidos.dinero d ON d.pedido_id = p.id \
         WHERE p.empresa_id = $1 AND p.fuente_id = $2 AND {NECESITA_DETALLE} \
         ORDER BY p.grupo IN ('entregado', 'devolucion', 'indemnizado_perdido') DESC, p.creado_en_origen DESC, p.id DESC \
         LIMIT $3"
    )))
    .bind(empresa.valor())
    .bind(fuente)
    .bind(i64::from(limite))
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)
}

/// Cuántos pedidos de la fuente necesitan su detalle.
pub(crate) async fn cuantos_sin_detalle(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
) -> Result<u32, ErrorPersistencia> {
    let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM pedidos.pedido p \
         LEFT JOIN pedidos.dinero d ON d.pedido_id = p.id \
         WHERE p.empresa_id = $1 AND p.fuente_id = $2 AND {NECESITA_DETALLE}"
    )))
    .bind(empresa.valor())
    .bind(fuente)
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

/// El origen no pudo dar el detalle de un pedido (ya no lo tiene, o respondió algo que no se entiende): se anota como
/// pedido sin dinero exacto (ni novedades del historial), para no volver a pedirlo hasta que termine en otro grupo.
pub(crate) async fn detalle_no_disponible(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    id_externo: i64,
    ahora: Timestamp,
) -> Result<(), ErrorPersistencia> {
    sqlx::query(
        "INSERT INTO pedidos.dinero (empresa_id, pedido_id, ganancia, comision, detalle_en, detalle_grupo, \
            novedades_leidas) \
         SELECT p.empresa_id, p.id, NULL, NULL, $4, p.grupo, true FROM pedidos.pedido p \
         WHERE p.empresa_id = $1 AND p.fuente_id = $2 AND p.id_externo = $3 \
         ON CONFLICT (pedido_id) DO UPDATE SET ganancia = NULL, comision = NULL, \
            detalle_en = EXCLUDED.detalle_en, detalle_grupo = EXCLUDED.detalle_grupo, novedades_leidas = true",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(id_externo)
    .bind(ahora.to_sqlx())
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}

/// Lo que llega con el pedido completo, listo para `jsonb_to_recordset`.
#[derive(Serialize)]
struct FilaDinero {
    id_externo: i64,
    ganancia: Option<i64>,
    comision: Option<i64>,
}

#[derive(Serialize)]
struct FilaCosto {
    id_externo: i64,
    posicion: usize,
    producto_id_externo: Option<i64>,
    costo: i64,
    del_pedido: bool,
}

/// DIN-01 y DIN-03 · Lo de dinero que trae la página, aunque el pedido no haya cambiado (los demás datos solo se tocan
/// si cambiaron):
///
/// - de los pedidos completos, su ganancia y su comisión, cuándo y en qué grupo quedaron (después de registrarlos), que ya
///   se leyeron sus novedades (NOV-01: el pedido completo trae su historial; si no lo trajera, no se vuelve a pedir
///   por eso), y el costo del día del pedido en cada línea que lo trae (manda sobre el que hubiera);
/// - de todos, el costo de las líneas que todavía no tienen (los pedidos guardados antes de que se guardara el costo, o
///   una línea que llegó sin él).
///
/// Las líneas de los pedidos `reescritos` (los que cambiaron y se acaban de guardar con su costo) no se vuelven a tocar.
///
/// Devuelve si guardó algo.
pub(crate) async fn guardar_dinero(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    fuente: i64,
    pedidos: &[&PedidoRecibido],
    reescritos: &HashSet<i64>,
    ahora: Timestamp,
) -> Result<bool, ErrorPersistencia> {
    let mut dinero = Vec::new();
    let mut costos = Vec::new();
    for p in pedidos {
        if let Some(d) = p.dinero {
            dinero.push(FilaDinero {
                id_externo: p.id_externo,
                ganancia: d.ganancia,
                comision: d.comision.map(|x| x.max(0)),
            });
        }
        if reescritos.contains(&p.id_externo) {
            continue;
        }
        for (i, l) in p.lineas.iter().enumerate() {
            if let Some(costo) = l.costo {
                costos.push(FilaCosto {
                    id_externo: p.id_externo,
                    posicion: i + 1,
                    producto_id_externo: l.producto_id_externo,
                    costo: costo.max(0),
                    del_pedido: l.costo_del_pedido,
                });
            }
        }
    }
    let mut guardados = 0;
    if !costos.is_empty() {
        let costos = serde_json::to_value(&costos).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
        // El del día del pedido manda; el de hoy, solo donde no hay costo.
        guardados += sqlx::query(
            "UPDATE pedidos.linea l SET costo = f.costo, costo_del_pedido = f.del_pedido \
             FROM jsonb_to_recordset($3) AS f(id_externo bigint, posicion smallint, producto_id_externo bigint, \
                costo bigint, del_pedido boolean) \
             JOIN pedidos.pedido p ON p.empresa_id = $1 AND p.fuente_id = $2 AND p.id_externo = f.id_externo \
             WHERE l.empresa_id = $1 AND l.pedido_id = p.id AND l.posicion = f.posicion \
               AND l.producto_id_externo IS NOT DISTINCT FROM f.producto_id_externo \
               AND ((f.del_pedido AND (l.costo, l.costo_del_pedido) IS DISTINCT FROM (f.costo, true)) \
                    OR (NOT f.del_pedido AND l.costo IS NULL))",
        )
        .bind(empresa.valor())
        .bind(fuente)
        .bind(costos)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?
        .rows_affected();
    }
    if dinero.is_empty() {
        return Ok(guardados > 0);
    }
    let dinero = serde_json::to_value(&dinero).map_err(|e| ErrorPersistencia::Otro(e.to_string()))?;
    guardados += sqlx::query(
        "INSERT INTO pedidos.dinero (empresa_id, pedido_id, ganancia, comision, detalle_en, detalle_grupo, \
            novedades_leidas) \
         SELECT p.empresa_id, p.id, f.ganancia, f.comision, $3, p.grupo, true \
         FROM jsonb_to_recordset($4) AS f(id_externo bigint, ganancia bigint, comision bigint) \
         JOIN pedidos.pedido p ON p.empresa_id = $1 AND p.fuente_id = $2 AND p.id_externo = f.id_externo \
         ON CONFLICT (pedido_id) DO UPDATE SET ganancia = EXCLUDED.ganancia, comision = EXCLUDED.comision, \
            detalle_en = EXCLUDED.detalle_en, detalle_grupo = EXCLUDED.detalle_grupo, \
            novedades_leidas = true",
    )
    .bind(empresa.valor())
    .bind(fuente)
    .bind(ahora.to_sqlx())
    .bind(dinero)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?
    .rows_affected();
    Ok(guardados > 0)
}
