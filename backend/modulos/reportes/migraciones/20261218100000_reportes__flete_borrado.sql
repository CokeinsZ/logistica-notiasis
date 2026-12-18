-- Módulo `reportes` · la calculadora (CAL-05, fase 10, 18/12/2026): el flete promedio de lo confirmado también en los
-- días ya borrados. `flete`: la suma de los fletes de esos pedidos, en la unidad menor de `moneda`. Lo que se guardó
-- antes no lo tiene (NULL): esas filas cuentan en los conteos y en el valor, pero no en el flete promedio. Dueño:
-- backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

ALTER TABLE reportes.pedidos_borrados ADD COLUMN flete bigint CHECK (flete >= 0);
