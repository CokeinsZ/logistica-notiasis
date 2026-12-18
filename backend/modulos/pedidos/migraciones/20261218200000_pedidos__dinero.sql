-- Módulo `pedidos` · el dinero de cada pedido (fase 11, lo que se toma de Optimux: DIN-01 a DIN-03, 18/12/2026). Todo en
-- la unidad menor de la moneda del pedido. Dueño: backend/modulos/pedidos. Iguales a docs/diseno/esquema.sql.

-- Si va con recaudo (el cliente paga al recibir; en Dropi, `rate_type`). NULL si el origen no lo dice.
ALTER TABLE pedidos.pedido ADD COLUMN con_recaudo boolean;

-- DIN-01 · Lo que cobra el proveedor por cada unidad. Desde una lista llega el precio de hoy del producto: se guarda la
-- primera vez que se ve la línea y no se cambia después (`costo_del_pedido` falso). Desde el pedido completo llega el del
-- día del pedido, que manda (`costo_del_pedido` verdadero). NULL si el origen no lo dice.
ALTER TABLE pedidos.linea
  ADD COLUMN costo nucleo.dinero,
  ADD COLUMN costo_del_pedido boolean NOT NULL DEFAULT false;

-- DIN-03 · Lo que dijo el origen la última vez que se pidió el pedido completo (uno por pedido): lo que gana la tienda
-- si se entrega (puede ser negativo) y la comisión, NULL si no lo dijo o no se pudo traer; cuándo, y en qué grupo estaba
-- el pedido. Se vuelve a pedir cuando el pedido termina en otro grupo (entregado, devuelto o perdido). Se borra con
-- el pedido.
CREATE TABLE pedidos.dinero (
  empresa_id     bigint NOT NULL,
  pedido_id      bigint PRIMARY KEY,
  ganancia       bigint,
  comision       nucleo.dinero,
  detalle_en     timestamptz NOT NULL,
  detalle_grupo  pedidos.grupo_estado NOT NULL,
  CONSTRAINT dinero_pedido_fk FOREIGN KEY (empresa_id, pedido_id)
    REFERENCES pedidos.pedido (empresa_id, id) ON DELETE CASCADE
);
CALL nucleo.aislar_por_empresa('pedidos.dinero');

-- Vistas publicadas para `reportes` (contratos de lectura, sin datos personales ni los retirados).
--
-- `v_linea` lleva ahora el costo de cada unidad (DIN-07: la rentabilidad por producto).
CREATE OR REPLACE VIEW pedidos.v_linea WITH (security_invoker = true) AS
SELECT l.empresa_id, l.pedido_id, l.posicion, l.producto_id_externo, l.nombre_producto, l.cantidad, l.producto_id,
       p.fecha_creacion, l.costo, l.costo_del_pedido
FROM pedidos.linea l
JOIN pedidos.pedido p ON p.id = l.pedido_id
WHERE p.retirado_en IS NULL;

-- DIN-02 y DIN-03 · El dinero de cada pedido: el costo de sus productos (NULL si a alguna línea le falta), la ganancia
-- exacta que mandó el origen y la que se usa: la exacta o, mientras no llegue, la estimada (total − costo − flete).
CREATE VIEW pedidos.v_dinero WITH (security_invoker = true) AS
SELECT p.id AS pedido_id, p.empresa_id, p.con_recaudo, l.costo, d.ganancia AS ganancia_exacta,
       coalesce(d.ganancia, p.total - l.costo - p.flete) AS ganancia,
       d.ganancia IS NOT NULL AS exacta
FROM pedidos.pedido p
LEFT JOIN LATERAL (
  SELECT CASE WHEN count(*) > 0 AND count(*) = count(x.costo) THEN sum(x.costo * x.cantidad)::bigint END AS costo
  FROM pedidos.linea x
  WHERE x.pedido_id = p.id
) l ON true
LEFT JOIN pedidos.dinero d ON d.pedido_id = p.id
WHERE p.retirado_en IS NULL;
