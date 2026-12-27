//! Los totales de los pedidos que se borran por la retención de 3 meses, sin datos personales, en el esquema propio
//! del módulo (`reportes.*_borrados`). Se calculan de las mismas vistas y con las mismas reglas que los reportes, y se
//! suman a lo que ya había: cada pedido se borra una sola vez, así que nada se cuenta dos veces. Van por tienda (la
//! fuente del pedido, `fuente_id`), para los reportes de una tienda; las gestiones y las atribuciones la toman de
//! `pedidos.v_fuente_del_pedido`, que trae también los retirados.
//!
//! Una función por reporte; todas reciben la empresa ($1) y los pedidos que se borran ($2).

use nucleo::{ErrorPersistencia, IdEmpresa};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};

use crate::api::TotalesGuardados;
use crate::infraestructura::dinero::{POR_DIA_DE_PRODUCTO, partes_de_producto};
use crate::infraestructura::resultados::{
    DE_LOS_PEDIDOS, EQUIPO, FRANJA, PERSONA, gestiones_de_confirmacion,
};
use crate::infraestructura::{logistica, novedades};

/// Corre una consulta con la empresa y los pedidos. La consulta se arma en el código con partes fijas (nunca con
/// datos: van como parámetros).
async fn ejecutar(
    c: &mut UnidadDeTrabajo,
    consulta: impl Into<String>,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
    sqlx::query(sqlx::AssertSqlSafe(consulta.into()))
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
    guardar_pedidos(c, empresa, pedidos).await?;
    guardar_productos(c, empresa, pedidos).await?;
    guardar_resultados(c, empresa, pedidos).await?;
    guardar_cancelaciones(c, empresa, pedidos).await?;
    novedades::guardar_borrados(c, empresa, pedidos).await?;
    logistica::guardar_borrados(c, empresa, pedidos).await?;
    guardar_efectividad(c, empresa, pedidos).await?;
    guardar_sin_marcar(c, empresa, pedidos).await?;
    contar(c, empresa, pedidos).await
}

/// Lo que agrupa el tablero (REP-01 a REP-04), sin los retirados (la vista no los trae), con su dinero: la suma de los
/// fletes (CAL-05) y de los costos y las ganancias de los que los tienen (DIN-04, DIN-05).
async fn guardar_pedidos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
    ejecutar(
        c,
        "INSERT INTO reportes.pedidos_borrados AS t \
           (empresa_id, fecha, fuente_id, grupo, estado, transportadora, departamento, ciudad, municipio_id, moneda, \
            pedidos, total, flete, costo, con_costo, ganancia, con_ganancia, exactas) \
         SELECT p.empresa_id, p.fecha_creacion, p.fuente_id, p.grupo, p.estado, p.transportadora, p.departamento, \
                p.ciudad, p.municipio_id, p.moneda, count(*), coalesce(sum(p.total), 0), coalesce(sum(p.flete), 0), \
                coalesce(sum(d.costo), 0), count(d.costo), coalesce(sum(d.ganancia), 0), count(d.ganancia), \
                count(*) FILTER (WHERE d.exacta) \
         FROM pedidos.v_pedido p JOIN pedidos.v_dinero d ON d.empresa_id = p.empresa_id AND d.pedido_id = p.id \
         WHERE p.empresa_id = $1 AND p.id = ANY($2) \
         GROUP BY p.empresa_id, p.fecha_creacion, p.fuente_id, p.grupo, p.estado, p.transportadora, p.departamento, \
                  p.ciudad, p.municipio_id, p.moneda \
         ON CONFLICT ON CONSTRAINT pedidos_borrados_uk \
         DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos, total = t.total + EXCLUDED.total, \
                       flete = t.flete + EXCLUDED.flete, costo = t.costo + EXCLUDED.costo, \
                       con_costo = t.con_costo + EXCLUDED.con_costo, ganancia = t.ganancia + EXCLUDED.ganancia, \
                       con_ganancia = t.con_ganancia + EXCLUDED.con_ganancia, exactas = t.exactas + EXCLUDED.exactas",
        empresa,
        pedidos,
    )
    .await
}

/// Las unidades de cada producto y su parte del dinero de cada pedido (DIN-07), redondeada por día como en la
/// rentabilidad.
async fn guardar_productos(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
    ejecutar(
        c,
        format!(
            "WITH {partes}, por_dia AS ({POR_DIA_DE_PRODUCTO}) \
             INSERT INTO reportes.productos_borrados AS t \
               (empresa_id, fecha, fuente_id, grupo, producto_id, producto_id_externo, nombre_producto, pedidos, \
                unidades, moneda, valor, flete, costo, con_costo, ganancia, con_ganancia, exactas) \
             SELECT $1, fecha_creacion, fuente_id, grupo::pedidos.grupo_estado, producto_id, producto_id_externo, \
                    nombre_producto, pedidos, unidades, moneda, valor, flete, costo, con_costo, ganancia, \
                    con_ganancia, exactas \
             FROM por_dia \
             ON CONFLICT ON CONSTRAINT productos_borrados_uk \
             DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos, unidades = t.unidades + EXCLUDED.unidades, \
                           moneda = coalesce(t.moneda, EXCLUDED.moneda), valor = t.valor + EXCLUDED.valor, \
                           flete = t.flete + EXCLUDED.flete, costo = t.costo + EXCLUDED.costo, \
                           con_costo = t.con_costo + EXCLUDED.con_costo, ganancia = t.ganancia + EXCLUDED.ganancia, \
                           con_ganancia = t.con_ganancia + EXCLUDED.con_ganancia, \
                           exactas = t.exactas + EXCLUDED.exactas",
            partes = partes_de_producto("l.empresa_id = $1 AND l.pedido_id = ANY($2)"),
        ),
        empresa,
        pedidos,
    )
    .await
}

/// El desempeño (REP-05): el resultado que gana en cada pedido, por día de la gestión, persona (y el equipo, sin
/// persona) y franja. Las gestiones de los retirados cuentan (el trabajo se hizo).
async fn guardar_resultados(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
    ejecutar(
        c,
        format!(
            "WITH {g}, {PERSONA}, {EQUIPO} \
             INSERT INTO reportes.resultados_borrados AS t \
               (empresa_id, fecha, fuente_id, usuario_id, resultado, franja, pedidos) \
             SELECT $1, fecha_operacion, fuente_id, usuario_id, resultado, {FRANJA}, count(*) \
             FROM (SELECT fecha_operacion, fuente_id, usuario_id, resultado, hora_operacion FROM persona \
                   UNION ALL \
                   SELECT fecha_operacion, fuente_id, NULL, resultado, hora_operacion FROM equipo) r \
             GROUP BY 2, 3, 4, 5, 6 \
             ON CONFLICT ON CONSTRAINT resultados_borrados_uk DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos",
            g = gestiones_de_confirmacion(DE_LOS_PEDIDOS),
        ),
        empresa,
        pedidos,
    )
    .await
}

/// REP-07 y DIN-06 · Los cancelados del equipo por motivo (el nombre de ese momento, así el motivo se puede borrar
/// después) con su valor, y por producto y motivo.
async fn guardar_cancelaciones(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
    let cancelados = format!(
        "{g}, {EQUIPO}, \
         cancelados AS ( \
           SELECT e.fecha_operacion, e.fuente_id, e.pedido_id, m.nombre AS motivo \
           FROM equipo e LEFT JOIN gestion.v_motivo m ON m.empresa_id = e.empresa_id AND m.id = e.motivo_id \
           WHERE e.resultado = 'cancelado')",
        g = gestiones_de_confirmacion(DE_LOS_PEDIDOS),
    );
    ejecutar(
        c,
        format!(
            "WITH {cancelados} \
             INSERT INTO reportes.cancelaciones_borradas AS t (empresa_id, fecha, fuente_id, motivo, pedidos, moneda, valor) \
             SELECT $1, k.fecha_operacion, k.fuente_id, k.motivo, count(*), min(p.moneda), coalesce(sum(p.total), 0) \
             FROM cancelados k LEFT JOIN pedidos.v_pedido p ON p.empresa_id = $1 AND p.id = k.pedido_id \
             GROUP BY 2, 3, 4 \
             ON CONFLICT ON CONSTRAINT cancelaciones_borradas_uk DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos, \
                moneda = coalesce(t.moneda, EXCLUDED.moneda), valor = t.valor + coalesce(EXCLUDED.valor, 0)"
        ),
        empresa,
        pedidos,
    )
    .await?;
    ejecutar(
        c,
        format!(
            "WITH {cancelados}, \
             productos AS ( \
               SELECT DISTINCT k.fecha_operacion, k.fuente_id, k.pedido_id, k.motivo, l.producto_id_externo, \
                      l.nombre_producto \
               FROM cancelados k JOIN pedidos.v_linea l ON l.empresa_id = $1 AND l.pedido_id = k.pedido_id) \
             INSERT INTO reportes.cancelaciones_por_producto_borradas AS t \
               (empresa_id, fecha, fuente_id, motivo, producto_id_externo, nombre_producto, pedidos) \
             SELECT $1, fecha_operacion, fuente_id, motivo, producto_id_externo, nombre_producto, count(*) \
             FROM productos GROUP BY 2, 3, 4, 5, 6 \
             ON CONFLICT ON CONSTRAINT cancelaciones_por_producto_borradas_uk \
             DO UPDATE SET pedidos = t.pedidos + EXCLUDED.pedidos"
        ),
        empresa,
        pedidos,
    )
    .await
}

/// REP-06 · La efectividad real: cada pedido en su última salida confirmada (día y quien la marcó), por su grupo de
/// hoy, como en `RepositorioReportes::confirmados_por_persona`. Sin los retirados (la vista no los trae).
async fn guardar_efectividad(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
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
    .await
}

/// Las salidas de pendiente que nadie marcó.
async fn guardar_sin_marcar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<(), ErrorPersistencia> {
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
    .await
}

/// Cuántos pedidos (sin los retirados) y de cuántos días se guardaron.
async fn contar(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    pedidos: &[i64],
) -> Result<TotalesGuardados, ErrorPersistencia> {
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
