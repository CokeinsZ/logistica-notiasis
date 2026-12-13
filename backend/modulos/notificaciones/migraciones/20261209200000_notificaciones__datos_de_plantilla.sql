-- Módulo `notificaciones` · NOT-10: los datos del pedido que salen marcados al abrir una plantilla (claves de las
-- variables, p. ej. {valor,direccion}). Van uno por línea donde el mensaje dice {datos} (o al final), y quien envía
-- el mensaje marca o desmarca los que quiera. Las claves las valida el dominio. Igual a docs/diseno/esquema.sql.

ALTER TABLE notificaciones.plantilla
  ADD COLUMN datos text[] NOT NULL DEFAULT '{}'
    CONSTRAINT plantilla_datos_ck CHECK (cardinality(datos) <= 30 AND array_position(datos, NULL) IS NULL);
