-- Módulo `pedidos` · vistas publicadas para `reportes` y `cortes` (fase 6), sin datos personales (ni nombre, ni
-- celular, ni dirección, ni notas del cliente) y sin los pedidos retirados. Son contratos de lectura: los otros
-- módulos no leen las tablas de `pedidos`. `security_invoker`: se evalúan con los permisos de quien consulta, así
-- que el aislamiento por empresa (RLS) también aplica. Iguales a docs/diseno/esquema.sql.

CREATE VIEW pedidos.v_pedido WITH (security_invoker = true) AS
SELECT p.id, p.empresa_id, p.fuente_id, p.id_externo, p.creado_en_origen, p.fecha_creacion, p.actualizado_en_origen,
       e.nombre AS estado, p.grupo, p.departamento, p.ciudad, p.municipio_id,
       p.transportadora, p.transportadora_id, p.guia, p.moneda, p.total, p.flete, p.tienda,
       p.cliente_id, p.resumen_productos, p.unidades
FROM pedidos.pedido p
JOIN pedidos.estado_externo e ON e.id = p.estado_externo_id
WHERE p.retirado_en IS NULL;

CREATE VIEW pedidos.v_linea WITH (security_invoker = true) AS
SELECT l.empresa_id, l.pedido_id, l.posicion, l.producto_id_externo, l.nombre_producto, l.cantidad, l.producto_id,
       p.fecha_creacion
FROM pedidos.linea l
JOIN pedidos.pedido p ON p.id = l.pedido_id
WHERE p.retirado_en IS NULL;

CREATE VIEW pedidos.v_historial_estado WITH (security_invoker = true) AS
SELECT h.id, h.empresa_id, h.pedido_id, h.grupo, h.grupo_anterior, h.ocurrido_en, h.fecha
FROM pedidos.historial_estado h
JOIN pedidos.pedido p ON p.id = h.pedido_id
WHERE p.retirado_en IS NULL;

CREATE VIEW pedidos.v_resumen_cliente WITH (security_invoker = true) AS
SELECT empresa_id, cliente_id,
       count(*)                                           AS pedidos,
       count(*) FILTER (WHERE grupo = 'entregado')        AS entregados,
       count(*) FILTER (WHERE grupo = 'devolucion')       AS devoluciones,
       count(*) FILTER (WHERE grupo = 'cancelado')        AS cancelados,
       count(*) FILTER (WHERE grupo IN ('pendiente_confirmacion', 'por_despachar', 'en_camino',
                                        'en_oficina', 'novedad'))  AS en_curso,
       max(creado_en_origen)                              AS ultimo_pedido_en
FROM pedidos.pedido
WHERE cliente_id IS NOT NULL AND retirado_en IS NULL
GROUP BY empresa_id, cliente_id;
