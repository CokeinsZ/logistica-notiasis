//! Los totales de los pedidos que se borran por la retención de 3 meses, sin datos personales, en el esquema propio
//! del módulo (`reportes.*_borrados`). Se calculan de las mismas vistas y con las mismas reglas que los reportes, y se
//! suman a lo que ya había: cada pedido se borra una sola vez, así que nada se cuenta dos veces. Van por tienda (la
//! fuente del pedido, `fuente_id`), para los reportes de una tienda; las gestiones y las atribuciones la toman de
//! `pedidos.v_fuente_del_pedido`, que trae también los retirados.

use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::TotalesGuardados;

async fn ejecutar(
    c: &mut UnidadDeTrabajo,
    consulta: &'static str,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
    sqlx::query(consulta)
        .bind(empresa.valor())
        .bind(pedidos)
        .execute(c.conexion())
        .await
        .map_err(a_error_persistencia)?;
    Ok(())
}

pub(crate) async fn guardar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<TotalesGuardados, ErrorPersistencia> {
    // Lo que agrupa el tablero (REP-01 a REP-04), sin los retirados (la vista no los trae), con la suma de los
    // fletes para la calculadora (CAL-05). Si la fila ya existía sin flete (guardada antes del 18/12/2026), sigue
    // sin él: su suma no estaría completa.
    ejecutar(
        c,
        "INSERT INTO reportes.pedidos_borrados AS t \
           (empresa_id, fecha, fuente_id, grupo, estado, transportadora, departamento, ciudad, municipio_id, moneda, \
            pedidos, total, flete) \
         SELECT empresa_id, fecha_creacion, fuente_id, grupo, estado, transportadora, departamento, ciudad, \
                municipio_id, moneda, count(*), coalesce(sum(total), 0), coalesce(sum(flete), 0) \
         FROM pedidos.v_pedido WHERE empresa_id = $1 AND id = ANY($2) \
         GROUP BY empresa_id, fecha_creacion, fuente_id, grupo, estado, transportadora, departamento, ciudad, \
                  municipio_id, moneda \
         ON CONFLICT ON CONSTRAINT pedidos_borrados_uk \
         DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos, total = t.total + EXCLUDED.total, \
                       flete = t.flete + EXCLUDED.flete",
        empresa,
        pedidos,
    )
    .await?;
    // Las unidades de cada producto.
    ejecutar(
        c,
        "INSERT INTO reportes.productos_borrados AS t \
           (empresa_id, fecha, fuente_id, grupo, producto_id, producto_id_externo, nombre_producto, pedidos, unidades) \
         SELECT l.empresa_id, l.fecha_creacion, p.fuente_id, p.grupo, l.producto_id, l.producto_id_externo, \
                l.nombre_producto, count(DISTINCT l.pedido_id), sum(l.cantidad) \
         FROM pedidos.v_linea l JOIN pedidos.v_pedido p ON p.id = l.pedido_id AND p.empresa_id = l.empresa_id \
         WHERE l.empresa_id = $1 AND l.pedido_id = ANY($2) \
         GROUP BY 1, 2, 3, 4, 5, 6, 7 \
         ON CONFLICT ON CONSTRAINT productos_borrados_uk \
         DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos, unidades = t.unidades + EXCLUDED.unidades",
        empresa,
        pedidos,
    )
    .await?;
    // El desempeño (REP-05): el resultado que gana en cada pedido, por día de la gestión, persona y franja, como en
    // `RepositorioReportes::resultados`. Las gestiones de los retirados cuentan (el trabajo se hizo).
    ejecutar(
        c,
        "WITH g AS ( \
           SELECT g.id, g.empresa_id, g.pedido_id, f.fuente_id, g.usuario_id, g.fecha_operacion, g.hora_operacion, \
                  g.registrada_en, \
                  CASE g.resultado WHEN 'confirmado' THEN 'confirmado' WHEN 'cancelado' THEN 'cancelado' \
                       ELSE 'gestionado' END AS resultado, \
                  CASE g.resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END AS prioridad \
           FROM gestion.v_gestion g \
           LEFT JOIN pedidos.v_fuente_del_pedido f ON f.empresa_id = g.empresa_id AND f.id = g.pedido_id \
           WHERE g.empresa_id = $1 AND g.proceso = 'confirmacion' AND g.pedido_id = ANY($2)), \
         persona AS ( \
           SELECT DISTINCT ON (fecha_operacion, usuario_id, pedido_id) \
                  empresa_id, fecha_operacion, fuente_id, usuario_id, resultado, hora_operacion \
           FROM g ORDER BY fecha_operacion, usuario_id, pedido_id, prioridad DESC, registrada_en DESC, id DESC), \
         equipo AS ( \
           SELECT DISTINCT ON (fecha_operacion, pedido_id) \
                  empresa_id, fecha_operacion, fuente_id, NULL::bigint AS usuario_id, resultado, hora_operacion \
           FROM g ORDER BY fecha_operacion, pedido_id, prioridad DESC, registrada_en DESC, id DESC) \
         INSERT INTO reportes.resultados_borrados AS t \
           (empresa_id, fecha, fuente_id, usuario_id, resultado, franja, pedidos) \
         SELECT empresa_id, fecha_operacion, fuente_id, usuario_id, resultado, \
                CASE WHEN hora_operacion < '12:00' THEN 0 WHEN hora_operacion < '18:00' THEN 1 ELSE 2 END, count(*) \
         FROM (SELECT * FROM persona UNION ALL SELECT * FROM equipo) r \
         GROUP BY 1, 2, 3, 4, 5, 6 \
         ON CONFLICT ON CONSTRAINT resultados_borrados_uk DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos",
        empresa,
        pedidos,
    )
    .await?;
    // REP-07 · Los cancelados del equipo por motivo (el nombre de ese momento), y por producto y motivo, como en
    // `RepositorioReportes::cancelados`.
    ejecutar(
        c,
        "WITH g AS ( \
           SELECT g.id, g.empresa_id, g.pedido_id, f.fuente_id, g.fecha_operacion, g.registrada_en, g.resultado, \
                  g.motivo_id, CASE g.resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END AS prioridad \
           FROM gestion.v_gestion g \
           LEFT JOIN pedidos.v_fuente_del_pedido f ON f.empresa_id = g.empresa_id AND f.id = g.pedido_id \
           WHERE g.empresa_id = $1 AND g.proceso = 'confirmacion' AND g.pedido_id = ANY($2)), \
         equipo AS ( \
           SELECT DISTINCT ON (fecha_operacion, pedido_id) \
                  empresa_id, fecha_operacion, pedido_id, fuente_id, resultado, motivo_id \
           FROM g ORDER BY fecha_operacion, pedido_id, prioridad DESC, registrada_en DESC, id DESC) \
         INSERT INTO reportes.cancelaciones_borradas AS t (empresa_id, fecha, fuente_id, motivo, pedidos) \
         SELECT e.empresa_id, e.fecha_operacion, e.fuente_id, m.nombre, count(*) \
         FROM equipo e LEFT JOIN gestion.v_motivo m ON m.empresa_id = e.empresa_id AND m.id = e.motivo_id \
         WHERE e.resultado = 'cancelado' \
         GROUP BY 1, 2, 3, 4 \
         ON CONFLICT ON CONSTRAINT cancelaciones_borradas_uk DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos",
        empresa,
        pedidos,
    )
    .await?;
    ejecutar(
        c,
        "WITH g AS ( \
           SELECT g.id, g.empresa_id, g.pedido_id, f.fuente_id, g.fecha_operacion, g.registrada_en, g.resultado, \
                  g.motivo_id, CASE g.resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END AS prioridad \
           FROM gestion.v_gestion g \
           LEFT JOIN pedidos.v_fuente_del_pedido f ON f.empresa_id = g.empresa_id AND f.id = g.pedido_id \
           WHERE g.empresa_id = $1 AND g.proceso = 'confirmacion' AND g.pedido_id = ANY($2)), \
         equipo AS ( \
           SELECT DISTINCT ON (fecha_operacion, pedido_id) \
                  empresa_id, fecha_operacion, pedido_id, fuente_id, resultado, motivo_id \
           FROM g ORDER BY fecha_operacion, pedido_id, prioridad DESC, registrada_en DESC, id DESC), \
         productos AS ( \
           SELECT DISTINCT e.empresa_id, e.fecha_operacion, e.fuente_id, e.pedido_id, m.nombre AS motivo, \
                  l.producto_id_externo, l.nombre_producto \
           FROM equipo e \
           LEFT JOIN gestion.v_motivo m ON m.empresa_id = e.empresa_id AND m.id = e.motivo_id \
           JOIN pedidos.v_linea l ON l.empresa_id = e.empresa_id AND l.pedido_id = e.pedido_id \
           WHERE e.resultado = 'cancelado') \
         INSERT INTO reportes.cancelaciones_por_producto_borradas AS t \
           (empresa_id, fecha, fuente_id, motivo, producto_id_externo, nombre_producto, pedidos) \
         SELECT empresa_id, fecha_operacion, fuente_id, motivo, producto_id_externo, nombre_producto, count(*) \
         FROM productos GROUP BY 1, 2, 3, 4, 5, 6 \
         ON CONFLICT ON CONSTRAINT cancelaciones_por_producto_borradas_uk \
         DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos",
        empresa,
        pedidos,
    )
    .await?;
    // REP-06 · La efectividad real: cada pedido en su última salida confirmada (día y quien la marcó), por su grupo
    // de hoy, como en `RepositorioReportes::confirmados_por_persona`. Sin los retirados (la vista no los trae).
    ejecutar(
        c,
        "WITH ultima AS ( \
           SELECT DISTINCT ON (pedido_id) empresa_id, pedido_id, usuario_id, fecha_operacion \
           FROM gestion.v_atribucion \
           WHERE empresa_id = $1 AND resultado = 'confirmado' AND pedido_id = ANY($2) \
           ORDER BY pedido_id, ocurrido_en DESC, historial_estado_id DESC) \
         INSERT INTO reportes.efectividad_borrada AS t (empresa_id, fecha, fuente_id, usuario_id, grupo, pedidos) \
         SELECT u.empresa_id, u.fecha_operacion, p.fuente_id, u.usuario_id, p.grupo, count(*) \
         FROM ultima u JOIN pedidos.v_pedido p ON p.empresa_id = u.empresa_id AND p.id = u.pedido_id \
         GROUP BY 1, 2, 3, 4, 5 \
         ON CONFLICT ON CONSTRAINT efectividad_borrada_uk DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos",
        empresa,
        pedidos,
    )
    .await?;
    // Las salidas de pendiente que nadie marcó.
    ejecutar(
        c,
        "INSERT INTO reportes.sin_marcar_borrados AS t (empresa_id, fecha, fuente_id, confirmados, cancelados) \
         SELECT a.empresa_id, a.fecha_operacion, f.fuente_id, count(*) FILTER (WHERE a.resultado = 'confirmado'), \
                count(*) FILTER (WHERE a.resultado = 'cancelado') \
         FROM gestion.v_atribucion a \
         LEFT JOIN pedidos.v_fuente_del_pedido f ON f.empresa_id = a.empresa_id AND f.id = a.pedido_id \
         WHERE a.empresa_id = $1 AND a.usuario_id IS NULL AND a.pedido_id = ANY($2) \
         GROUP BY a.empresa_id, a.fecha_operacion, f.fuente_id \
         ON CONFLICT ON CONSTRAINT sin_marcar_borrados_uk DO UPDATE \
         SET confirmados = t.confirmados + EXCLUDED.confirmados, cancelados = t.cancelados + EXCLUDED.cancelados",
        empresa,
        pedidos,
    )
    .await?;

    let (contados, dias): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(DISTINCT fecha_creacion) FROM pedidos.v_pedido WHERE empresa_id = $1 AND id = ANY($2)",
    )
    .bind(empresa.valor())
    .bind(pedidos)
    .fetch_one(c.conexion())
    .await
    .map_err(a_error_persistencia)?;
    Ok(TotalesGuardados {
        pedidos: u64::try_from(contados).unwrap_or(0),
        dias: u64::try_from(dias).unwrap_or(0),
    })
}
