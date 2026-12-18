-- Módulo `envios` · ENV-02: una ciudad puede no tener transportadora para todos sus productos, solo la de algunos
-- (pedido del dueño, 18/12/2026): «Ninguna» en la de la ciudad, y la de cada producto en `recomendacion_producto`.
-- Los productos que no están allí quedan sin transportadora recomendada en esa ciudad. Sin la de la ciudad no hay
-- alterna. Que tenga al menos un producto lo revisa la aplicación (la ciudad y sus productos se guardan juntos).
-- Igual a docs/diseno/esquema.sql.

ALTER TABLE envios.recomendacion ALTER COLUMN transportadora_id DROP NOT NULL;
ALTER TABLE envios.recomendacion ADD CONSTRAINT recomendacion_alterna_sin_transportadora_ck
  CHECK (transportadora_id IS NOT NULL OR alterna_id IS NULL);
