-- OPS-01 · De qué fila del Google Sheets del sistema anterior vino cada gestión y cada nota (`vj importar-sheets`):
-- una segunda importación (la final del día D, después de una de prueba) no las repite. NULL en lo registrado en la
-- plataforma. La clave junta el ID corto del Sheets con el pedido, la fecha y la hora: el ID solo puede repetirse.
ALTER TABLE gestion.gestion ADD COLUMN id_legado text CHECK (length(id_legado) BETWEEN 1 AND 120);
ALTER TABLE gestion.nota    ADD COLUMN id_legado text CHECK (length(id_legado) BETWEEN 1 AND 120);
CREATE UNIQUE INDEX gestion_legado_uk ON gestion.gestion (empresa_id, id_legado) WHERE id_legado IS NOT NULL;
CREATE UNIQUE INDEX nota_legado_uk    ON gestion.nota (empresa_id, id_legado) WHERE id_legado IS NOT NULL;
