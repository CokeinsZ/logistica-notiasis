//! DIN-07 · El SQL que comparten la rentabilidad por producto y el borrado mensual: cómo se reparte el dinero de un
//! pedido entre sus productos y cómo se redondea por día. Los dos lo hacen igual, así lo borrado suma lo mismo que antes
//! de borrar.

/// Las líneas de unos pedidos (`filtro`, un texto fijo del código sobre `pedidos.v_linea l`; `$1` es la empresa) con
/// su parte del dinero de su pedido: según su costo si todas las líneas del pedido lo tienen; si no, según sus
/// unidades. Dos CTE, `l` y `partes`.
pub(crate) fn partes_de_producto(filtro: &'static str) -> String {
    format!(
        "l AS ( \
           SELECT l.pedido_id, l.producto_id, l.producto_id_externo, l.nombre_producto, l.cantidad, l.costo, \
                  count(*) OVER w AS lineas, count(l.costo) OVER w AS con_costo, \
                  sum(l.cantidad) OVER w AS unidades, sum(l.costo * l.cantidad) OVER w AS costo_total \
           FROM pedidos.v_linea l \
           WHERE {filtro} \
           WINDOW w AS (PARTITION BY l.pedido_id)), \
         partes AS ( \
           SELECT l.pedido_id, l.producto_id, l.producto_id_externo, l.nombre_producto, l.cantidad, p.fecha_creacion, \
                  p.fuente_id, p.moneda, p.grupo::text AS grupo, p.total, p.flete, d.costo, d.ganancia, d.exacta, \
                  CASE WHEN l.con_costo = l.lineas AND l.costo_total > 0 \
                         THEN (l.costo * l.cantidad)::numeric / l.costo_total \
                       WHEN l.unidades > 0 THEN l.cantidad::numeric / l.unidades \
                       ELSE 1.0 / l.lineas END AS peso \
           FROM l \
           JOIN pedidos.v_pedido p ON p.empresa_id = $1 AND p.id = l.pedido_id \
           JOIN pedidos.v_dinero d ON d.empresa_id = $1 AND d.pedido_id = l.pedido_id)"
    )
}

/// El dinero de cada producto (de `partes`) por día, tienda y grupo, redondeado ahí: el mismo corte que guarda el
/// borrado mensual (`reportes.productos_borrados`).
pub(crate) const POR_DIA_DE_PRODUCTO: &str = "SELECT fecha_creacion, fuente_id, grupo, producto_id, producto_id_externo, \
       nombre_producto, min(moneda) AS moneda, count(DISTINCT pedido_id) AS pedidos, sum(cantidad) AS unidades, \
       round(sum(total * peso)) AS valor, round(sum(flete * peso)) AS flete, \
       coalesce(round(sum(costo * peso) FILTER (WHERE costo IS NOT NULL)), 0) AS costo, \
       count(DISTINCT pedido_id) FILTER (WHERE costo IS NOT NULL) AS con_costo, \
       coalesce(round(sum(ganancia * peso) FILTER (WHERE ganancia IS NOT NULL)), 0) AS ganancia, \
       count(DISTINCT pedido_id) FILTER (WHERE ganancia IS NOT NULL) AS con_ganancia, \
       count(DISTINCT pedido_id) FILTER (WHERE exacta) AS exactas \
     FROM partes GROUP BY fecha_creacion, fuente_id, grupo, producto_id, producto_id_externo, nombre_producto";
