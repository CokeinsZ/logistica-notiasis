-- Módulo `gestion` · vistas publicadas para `reportes` y `cortes` (fase 6), sin datos personales (sin el texto de
-- las notas). `security_invoker`: el aislamiento por empresa (RLS) también aplica. Iguales a docs/diseno/esquema.sql.
--
-- Las gestiones anuladas no cuentan (como en el sistema anterior). Las de pedidos retirados sí: el trabajo se hizo.

CREATE VIEW gestion.v_gestion WITH (security_invoker = true) AS
SELECT g.id, g.empresa_id, g.pedido_id, g.proceso, g.resultado, g.usuario_id, g.registrada_en,
       g.fecha_operacion, g.hora_operacion, g.programada_para, g.esperando_anticipo, g.motivo_id
FROM gestion.gestion g
WHERE g.anulada_en IS NULL;

-- Cada salida de pendiente con quien la marcó (`usuario_id`) o sin marcar (NULL). `creado_en`: cuándo se supo (lo
-- «del corte» se cuenta por aquí, como las filas de la pestaña Cambios del sistema anterior).
CREATE VIEW gestion.v_atribucion WITH (security_invoker = true) AS
SELECT a.historial_estado_id, a.empresa_id, a.pedido_id, a.resultado, a.usuario_id, a.ocurrido_en,
       a.fecha_operacion, a.creado_en
FROM gestion.atribucion a;
