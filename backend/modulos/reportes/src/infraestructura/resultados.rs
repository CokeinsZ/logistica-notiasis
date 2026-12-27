//! El resultado que gana en cada pedido y día (REP-05 y REP-07), en un solo lugar: de las gestiones de confirmación que
//! no se anularon (`gestion.v_gestion`), gana confirmado, luego cancelado y luego lo demás («gestionado»); a igual
//! resultado, la última. Lo usan el desempeño, los motivos de cancelación y sus totales de lo borrado, así dan lo mismo.
//! Son partes fijas de SQL: los datos van siempre como parámetros.

/// `g`: las gestiones de confirmación que cumplen `filtro` (sobre `g`, `gestion.v_gestion`, y `f`, la tienda de su
/// pedido en `pedidos.v_fuente_del_pedido`, que trae también los retirados), con su tienda (`fuente_id`), el
/// resultado como se cuenta y su prioridad.
pub(crate) fn gestiones_de_confirmacion(filtro: &str) -> String {
    format!(
        "g AS ( \
           SELECT g.id, g.empresa_id, g.pedido_id, f.fuente_id, g.usuario_id, g.fecha_operacion, g.hora_operacion, \
                  g.registrada_en, g.motivo_id, \
                  CASE g.resultado WHEN 'confirmado' THEN 'confirmado' WHEN 'cancelado' THEN 'cancelado' \
                       ELSE 'gestionado' END AS resultado, \
                  CASE g.resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END AS prioridad \
           FROM gestion.v_gestion g \
           LEFT JOIN pedidos.v_fuente_del_pedido f ON f.empresa_id = g.empresa_id AND f.id = g.pedido_id \
           WHERE g.proceso = 'confirmacion' AND {filtro})"
    )
}

/// Las gestiones de un periodo ($2 y $3, por su día) y una tienda ($4, o NULL: todas) de la empresa ($1).
pub(crate) const DEL_PERIODO: &str =
    "g.empresa_id = $1 AND g.fecha_operacion BETWEEN $2 AND $3 AND ($4::bigint IS NULL OR f.fuente_id = $4)";

/// Las gestiones de unos pedidos ($2) de la empresa ($1), los que se van a borrar.
pub(crate) const DE_LOS_PEDIDOS: &str = "g.empresa_id = $1 AND g.pedido_id = ANY($2)";

/// `equipo`: de `g`, el resultado que gana en cada pedido y día.
pub(crate) const EQUIPO: &str = "equipo AS ( \
     SELECT DISTINCT ON (fecha_operacion, pedido_id) * FROM g \
     ORDER BY fecha_operacion, pedido_id, prioridad DESC, registrada_en DESC, id DESC)";

/// `persona`: de `g`, el resultado que gana en cada pedido, día y persona.
pub(crate) const PERSONA: &str = "persona AS ( \
     SELECT DISTINCT ON (fecha_operacion, usuario_id, pedido_id) * FROM g \
     ORDER BY fecha_operacion, usuario_id, pedido_id, prioridad DESC, registrada_en DESC, id DESC)";

/// La franja de una hora del día: 0 antes de las 12:00, 1 hasta las 18:00 y 2 después.
pub(crate) const FRANJA: &str =
    "CASE WHEN hora_operacion < '12:00' THEN 0 WHEN hora_operacion < '18:00' THEN 1 ELSE 2 END";
