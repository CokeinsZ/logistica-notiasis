-- Módulo `dropi` · desde qué día están todos los pedidos de una cuenta (LOG-05, 31/12/2026): con él, un reporte avisa
-- cuando compara con días que no se trajeron de Dropi. Dueño: backend/modulos/dropi. Igual a docs/diseno/esquema.sql.
--
-- Empieza el día en que se conectó la cuenta y retrocede con el historial (DRO-05). No sale de `historial_cursor`,
-- porque ese vuelve a empezar al recargar el historial y los pedidos que ya estaban siguen ahí.
ALTER TABLE dropi.cuenta ADD COLUMN completa_desde date NOT NULL DEFAULT current_date;

UPDATE dropi.cuenta c
SET completa_desde = least((c.creado_en AT TIME ZONE p.zona_horaria)::date, c.historial_cursor + 1)
FROM dropi.pais p
WHERE p.codigo = c.pais;
