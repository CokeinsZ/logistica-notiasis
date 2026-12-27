//! LOG-01 a LOG-08 · Las consultas de la logística (fase 13). La misma parte de SQL arma cada pedido confirmado con su
//! producto principal, sus tiempos y su dinero, para la pantalla y para los totales de lo que se borra: así dan lo
//! mismo antes y después del borrado.
//!
//! De `pedidos` se leen las vistas publicadas: `v_pedido`, `v_linea` (el producto principal), `v_historial_estado`
//! (los tiempos) y `v_dinero` (el recaudo y la ganancia, exacta o estimada).

use jiff::Timestamp;
use jiff_sqlx::ToSqlx;
use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::dominio::Periodo;
use crate::dominio::logistica::{ConteoDeGrupo, Hoja, Medidas, Tiempo};

/// Los segundos de `desde` a `hasta`, si los dos existen y van en orden.
fn segundos(desde: &str, hasta: &str) -> String {
    format!("CASE WHEN {hasta} >= {desde} THEN extract(epoch FROM {hasta} - {desde})::bigint END")
}

/// `por_pedido`: cada pedido confirmado (ni pendiente ni cancelado) del `filtro` (sobre `p`, `pedidos.v_pedido`), con
/// su producto principal (el de más unidades; a igual, el primero), transportadora, departamento y ciudad (sin texto:
/// «Sin …»), su recaudo, su flete y su ganancia, y los segundos hasta confirmar (desde que se creó hasta que salió de
/// pendiente), despachar (hasta que la transportadora lo recogió), entregar y devolver (desde que salió) y, de los que
/// siguen en camino, en oficina o en novedad, en curso hasta `ahora` (una expresión de SQL fija: un parámetro o NULL).
pub(crate) fn logistica_de(filtro: &str, ahora: &str) -> String {
    let confirmar = segundos("b.creado_en_origen", "m.confirmado");
    let despachar = segundos("m.confirmado", "m.despachado");
    let entregar = segundos("m.despachado", "m.entregado");
    let devolver = segundos("m.despachado", "m.devuelto");
    let en_curso = segundos("m.despachado", ahora);
    format!(
        "base AS ( \
           SELECT p.id, p.empresa_id, p.fecha_creacion, p.fuente_id, p.moneda, p.creado_en_origen, p.grupo, p.total, \
                  p.flete, \
                  coalesce(nullif(btrim(p.transportadora), ''), 'Sin transportadora') AS transportadora, \
                  coalesce(nullif(btrim(p.departamento), ''), 'Sin departamento') AS departamento, \
                  coalesce(nullif(btrim(p.ciudad), ''), 'Sin ciudad') AS ciudad \
           FROM pedidos.v_pedido p \
           WHERE {filtro} AND p.grupo NOT IN ('pendiente_confirmacion', 'cancelado')), \
         principal AS ( \
           SELECT DISTINCT ON (l.pedido_id) l.pedido_id, l.producto_id_externo, l.nombre_producto \
           FROM pedidos.v_linea l JOIN base b ON b.id = l.pedido_id \
           ORDER BY l.pedido_id, l.cantidad DESC, l.posicion), \
         momentos AS ( \
           SELECT h.pedido_id, \
                  min(h.ocurrido_en) FILTER (WHERE h.grupo_anterior = 'pendiente_confirmacion' \
                    AND h.grupo NOT IN ('pendiente_confirmacion', 'cancelado')) AS confirmado, \
                  min(h.ocurrido_en) FILTER (WHERE h.grupo IN ('en_camino', 'en_oficina', 'novedad')) AS despachado, \
                  min(h.ocurrido_en) FILTER (WHERE h.grupo = 'entregado') AS entregado, \
                  min(h.ocurrido_en) FILTER (WHERE h.grupo = 'devolucion') AS devuelto \
           FROM pedidos.v_historial_estado h JOIN base b ON b.id = h.pedido_id \
           GROUP BY h.pedido_id), \
         por_pedido AS ( \
           SELECT b.empresa_id, b.fecha_creacion, b.fuente_id, b.moneda, pr.producto_id_externo, \
                  coalesce(pr.nombre_producto, 'Sin producto') AS nombre_producto, b.transportadora, b.departamento, \
                  b.ciudad, b.grupo, d.con_recaudo, b.total, b.flete, d.ganancia, \
                  {confirmar} AS s_confirmar, {despachar} AS s_despachar, {entregar} AS s_entregar, \
                  {devolver} AS s_devolver, \
                  CASE WHEN b.grupo IN ('en_camino', 'en_oficina', 'novedad') THEN {en_curso} END AS s_en_curso \
           FROM base b \
           LEFT JOIN principal pr ON pr.pedido_id = b.id \
           LEFT JOIN momentos m ON m.pedido_id = b.id \
           LEFT JOIN pedidos.v_dinero d ON d.empresa_id = b.empresa_id AND d.pedido_id = b.id)"
    )
}

/// Las sumas de `por_pedido`, en el orden de las columnas de `reportes.logistica_borrada`.
const SUMAS: &str = "count(*), count(*) FILTER (WHERE con_recaudo), count(*) FILTER (WHERE NOT con_recaudo), \
     coalesce(sum(flete), 0), coalesce(sum(ganancia), 0), count(ganancia), \
     coalesce(sum(s_confirmar), 0), count(s_confirmar), coalesce(sum(s_despachar), 0), count(s_despachar), \
     coalesce(sum(s_entregar), 0), count(s_entregar), coalesce(sum(s_devolver), 0), count(s_devolver), \
     coalesce(sum(total), 0)";

#[derive(sqlx::FromRow)]
struct FilaDeHoja {
    moneda: String,
    producto_id_externo: Option<i64>,
    nombre_producto: String,
    transportadora: String,
    departamento: String,
    ciudad: String,
    grupo: String,
    pedidos: i64,
    con_recaudo: i64,
    sin_recaudo: i64,
    flete: i64,
    ganancia: i64,
    con_ganancia: i64,
    segundos_confirmar: i64,
    medidos_confirmar: i64,
    segundos_despachar: i64,
    medidos_despachar: i64,
    segundos_entregar: i64,
    medidos_entregar: i64,
    segundos_devolver: i64,
    medidos_devolver: i64,
    valor: i64,
    segundos_en_curso: i64,
    medidos_en_curso: i64,
}

fn contar(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn tiempo(segundos: i64, medidos: i64) -> Tiempo {
    Tiempo {
        segundos,
        medidos: contar(medidos),
    }
}

impl From<FilaDeHoja> for Hoja {
    fn from(f: FilaDeHoja) -> Self {
        let medidas = Medidas::de(&ConteoDeGrupo {
            grupo: f.grupo,
            pedidos: contar(f.pedidos),
            con_recaudo: contar(f.con_recaudo),
            sin_recaudo: contar(f.sin_recaudo),
            valor: f.valor,
            flete: f.flete,
            ganancia: f.ganancia,
            con_ganancia: contar(f.con_ganancia),
            confirmar: tiempo(f.segundos_confirmar, f.medidos_confirmar),
            despachar: tiempo(f.segundos_despachar, f.medidos_despachar),
            entregar: tiempo(f.segundos_entregar, f.medidos_entregar),
            devolver: tiempo(f.segundos_devolver, f.medidos_devolver),
            en_curso: tiempo(f.segundos_en_curso, f.medidos_en_curso),
        });
        Self {
            moneda: f.moneda,
            producto_id_externo: f.producto_id_externo,
            nombre_producto: f.nombre_producto,
            transportadora: f.transportadora,
            departamento: f.departamento,
            ciudad: f.ciudad,
            medidas,
        }
    }
}

/// LOG-01 a LOG-08 · Las hojas del periodo y la tienda (también lo borrado), en todas las monedas, ordenadas: cada una
/// es un grupo de hoy de un producto principal, una transportadora, un departamento y una ciudad. El tiempo en curso
/// se mide hasta `ahora` (lo borrado no lo tiene).
pub(crate) async fn hojas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    periodo: Periodo,
    tienda: Option<i64>,
    ahora: Timestamp,
) -> Result<Vec<Hoja>, ErrorPersistencia> {
    let cte = logistica_de(
        "p.empresa_id = $1 AND p.fecha_creacion BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR p.fuente_id = $4)",
        "$5::timestamptz",
    );
    let filas: Vec<FilaDeHoja> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH {cte} \
         SELECT moneda, producto_id_externo, nombre_producto, transportadora, departamento, ciudad, grupo, \
                sum(pedidos)::bigint AS pedidos, sum(con_recaudo)::bigint AS con_recaudo, \
                sum(sin_recaudo)::bigint AS sin_recaudo, sum(flete)::bigint AS flete, \
                sum(ganancia)::bigint AS ganancia, sum(con_ganancia)::bigint AS con_ganancia, \
                sum(segundos_confirmar)::bigint AS segundos_confirmar, \
                sum(medidos_confirmar)::bigint AS medidos_confirmar, \
                sum(segundos_despachar)::bigint AS segundos_despachar, \
                sum(medidos_despachar)::bigint AS medidos_despachar, \
                sum(segundos_entregar)::bigint AS segundos_entregar, \
                sum(medidos_entregar)::bigint AS medidos_entregar, \
                sum(segundos_devolver)::bigint AS segundos_devolver, \
                sum(medidos_devolver)::bigint AS medidos_devolver, sum(valor)::bigint AS valor, \
                sum(segundos_en_curso)::bigint AS segundos_en_curso, \
                sum(medidos_en_curso)::bigint AS medidos_en_curso \
         FROM ( \
           SELECT moneda, producto_id_externo, nombre_producto, transportadora, departamento, ciudad, \
                  grupo::text AS grupo, {SUMAS}, coalesce(sum(s_en_curso), 0), count(s_en_curso) \
           FROM por_pedido GROUP BY 1, 2, 3, 4, 5, 6, 7 \
           UNION ALL \
           SELECT moneda, producto_id_externo, nombre_producto, transportadora, departamento, ciudad, grupo::text, \
                  pedidos, con_recaudo, sin_recaudo, flete, ganancia, con_ganancia, segundos_confirmar, \
                  medidos_confirmar, segundos_despachar, medidos_despachar, segundos_entregar, medidos_entregar, \
                  segundos_devolver, medidos_devolver, valor, 0, 0 \
           FROM reportes.logistica_borrada \
           WHERE empresa_id = $1 AND fecha BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR fuente_id = $4) \
         ) x(moneda, producto_id_externo, nombre_producto, transportadora, departamento, ciudad, grupo, pedidos, \
             con_recaudo, sin_recaudo, flete, ganancia, con_ganancia, segundos_confirmar, medidos_confirmar, \
             segundos_despachar, medidos_despachar, segundos_entregar, medidos_entregar, segundos_devolver, \
             medidos_devolver, valor, segundos_en_curso, medidos_en_curso) \
         GROUP BY 1, 2, 3, 4, 5, 6, 7 ORDER BY 1, 2, 3, 4, 5, 6, 7"
    )))
    .bind(empresa.valor())
    .bind(periodo.desde.to_sqlx())
    .bind(periodo.hasta.to_sqlx())
    .bind(tienda)
    .bind(ahora.to_sqlx())
    .fetch_all(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(filas.into_iter().map(Into::into).collect())
}

/// Retención · Guarda la logística de los pedidos que se van a borrar ($1 empresa, $2 sus ID), sumada a la que ya había.
/// Sin el tiempo en curso: depende del momento en que se mira.
pub(crate) async fn guardar_borrados(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
    let cte = logistica_de("p.empresa_id = $1 AND p.id = ANY($2)", "NULL::timestamptz");
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "WITH {cte} \
         INSERT INTO reportes.logistica_borrada AS t \
           (empresa_id, fecha, fuente_id, moneda, producto_id_externo, nombre_producto, transportadora, departamento, \
            ciudad, grupo, pedidos, con_recaudo, sin_recaudo, flete, ganancia, con_ganancia, segundos_confirmar, \
            medidos_confirmar, segundos_despachar, medidos_despachar, segundos_entregar, medidos_entregar, \
            segundos_devolver, medidos_devolver, valor) \
         SELECT empresa_id, fecha_creacion, fuente_id, moneda, producto_id_externo, nombre_producto, transportadora, \
                departamento, ciudad, grupo, {SUMAS} \
         FROM por_pedido GROUP BY 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 \
         ON CONFLICT ON CONSTRAINT logistica_borrada_uk DO UPDATE SET \
            pedidos = t.pedidos + EXCLUDED.pedidos, con_recaudo = t.con_recaudo + EXCLUDED.con_recaudo, \
            sin_recaudo = t.sin_recaudo + EXCLUDED.sin_recaudo, flete = t.flete + EXCLUDED.flete, \
            ganancia = t.ganancia + EXCLUDED.ganancia, con_ganancia = t.con_ganancia + EXCLUDED.con_ganancia, \
            segundos_confirmar = t.segundos_confirmar + EXCLUDED.segundos_confirmar, \
            medidos_confirmar = t.medidos_confirmar + EXCLUDED.medidos_confirmar, \
            segundos_despachar = t.segundos_despachar + EXCLUDED.segundos_despachar, \
            medidos_despachar = t.medidos_despachar + EXCLUDED.medidos_despachar, \
            segundos_entregar = t.segundos_entregar + EXCLUDED.segundos_entregar, \
            medidos_entregar = t.medidos_entregar + EXCLUDED.medidos_entregar, \
            segundos_devolver = t.segundos_devolver + EXCLUDED.segundos_devolver, \
            medidos_devolver = t.medidos_devolver + EXCLUDED.medidos_devolver, valor = t.valor + EXCLUDED.valor"
    )))
    .bind(empresa.valor())
    .bind(pedidos)
    .execute(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(())
}
