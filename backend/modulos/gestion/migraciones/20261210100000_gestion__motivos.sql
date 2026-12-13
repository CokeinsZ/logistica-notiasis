-- Módulo `gestion` · CFG-04 y GES-06 (fase 8): los motivos de cancelación los edita el administrador con concurrencia
-- optimista (`version`, como las etiquetas) y `reportes` los nombra por la vista publicada `gestion.v_motivo` (REP-07).
-- Dueño: backend/modulos/gestion. Iguales a docs/diseno/esquema.sql.

ALTER TABLE gestion.motivo ADD COLUMN version integer NOT NULL DEFAULT 1;

-- En cuántas gestiones está cada motivo (la página de motivos; uno ya usado no se borra, se desactiva) y la revisión
-- de la llave `gestion_motivo_fk` al borrar uno.
CREATE INDEX gestion_motivo_idx ON gestion.gestion (empresa_id, motivo_id) WHERE motivo_id IS NOT NULL;

-- Los motivos con su nombre, sin datos personales. `security_invoker`: el aislamiento por empresa (RLS) también aplica.
CREATE VIEW gestion.v_motivo WITH (security_invoker = true) AS
SELECT m.id, m.empresa_id, m.proceso, m.nombre
FROM gestion.motivo m;
