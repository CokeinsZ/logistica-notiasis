-- Módulo `dropi` · DIN-03 (fase 11, 18/12/2026): la estrategia «detalle» pide a Dropi el pedido completo
-- (`GET /myorders/{id}`) de los que lo necesitan, para la ganancia exacta y el costo del día del pedido, con la
-- capacidad que sobra. `detalle_en`: cuándo empezó su última pasada; `detalles_pendientes`: cuántos pedidos de la cuenta
-- lo necesitaban al terminar la última vuelta (lo cuenta `pedidos`): con más de cero, el planificador la programa.
-- Dueño: backend/modulos/dropi. Iguales a docs/diseno/esquema.sql.

ALTER TABLE dropi.cuenta
  ADD COLUMN detalle_en timestamptz,
  ADD COLUMN detalles_pendientes integer NOT NULL DEFAULT 0 CHECK (detalles_pendientes >= 0);

ALTER TABLE dropi.ejecucion DROP CONSTRAINT ejecucion_estrategias_check;
ALTER TABLE dropi.ejecucion ADD CONSTRAINT ejecucion_estrategias_check
  CHECK (estrategias <@ ARRAY['pedidos', 'pendientes', 'nuevos', 'cambios', 'conciliacion', 'historial', 'detalle']);
