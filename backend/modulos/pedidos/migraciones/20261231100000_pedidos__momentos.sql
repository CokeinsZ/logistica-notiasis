-- Módulo `pedidos` · los momentos de cada pedido (LOG-02, 31/12/2026): cuándo se confirmó, salió, se entregó y se
-- devolvió según su historial en el origen. Dueño: backend/modulos/pedidos. Iguales a docs/diseno/esquema.sql.
--
-- El historial de estados (`pedidos.historial_estado`) solo tiene los cambios que vio la sincronización: a un pedido que
-- ya estaba entregado cuando se conectó la tienda le falta cuándo salió. No se reescribe, porque de él salen los cortes y
-- el desempeño del equipo; los momentos del origen van aparte.
--
-- Una fila por pedido desde que se leyó su historial completo (también si no se pudo traer: sus momentos quedan NULL).
-- Un pedido que avanzó y no la tiene se pide completo una vez. Se borra con el pedido.
CREATE TABLE pedidos.momentos (
  empresa_id     bigint NOT NULL,
  pedido_id      bigint PRIMARY KEY,
  confirmado_en  timestamptz,
  despachado_en  timestamptz,
  entregado_en   timestamptz,
  devuelto_en    timestamptz,
  CONSTRAINT momentos_pedido_fk FOREIGN KEY (empresa_id, pedido_id)
    REFERENCES pedidos.pedido (empresa_id, id) ON DELETE CASCADE
);
CALL nucleo.aislar_por_empresa('pedidos.momentos');

-- Que el pedido tenga sus momentos dice lo mismo: se leyó su historial, con sus novedades (NOV-01).
ALTER TABLE pedidos.dinero DROP COLUMN novedades_leidas;

-- Vista publicada para `reportes` (contrato de lectura, sin datos personales ni los retirados): los momentos de cada
-- pedido, los de su historial en el origen o, mientras no se lea (o si avanzó después), los que vio la sincronización.
-- `confirmado_en`: cuando salió de pendiente hacia un grupo que no es cancelado; `despachado_en`: la primera vez en
-- camino, en oficina o en novedad.
CREATE VIEW pedidos.v_momentos WITH (security_invoker = true) AS
SELECT p.id AS pedido_id, p.empresa_id,
       coalesce(m.confirmado_en, h.confirmado_en) AS confirmado_en,
       coalesce(m.despachado_en, h.despachado_en) AS despachado_en,
       coalesce(m.entregado_en, h.entregado_en)   AS entregado_en,
       coalesce(m.devuelto_en, h.devuelto_en)     AS devuelto_en
FROM pedidos.pedido p
LEFT JOIN pedidos.momentos m ON m.pedido_id = p.id
LEFT JOIN LATERAL (
  SELECT min(x.ocurrido_en) FILTER (WHERE x.grupo_anterior = 'pendiente_confirmacion'
                                      AND x.grupo NOT IN ('pendiente_confirmacion', 'cancelado')) AS confirmado_en,
         min(x.ocurrido_en) FILTER (WHERE x.grupo IN ('en_camino', 'en_oficina', 'novedad'))      AS despachado_en,
         min(x.ocurrido_en) FILTER (WHERE x.grupo = 'entregado')                                  AS entregado_en,
         min(x.ocurrido_en) FILTER (WHERE x.grupo = 'devolucion')                                 AS devuelto_en
  FROM pedidos.historial_estado x
  WHERE x.pedido_id = p.id
) h ON true
WHERE p.retirado_en IS NULL;
