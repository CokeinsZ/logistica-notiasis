-- Módulo `auditoria` · acciones sensibles, de solo inserción.
-- Dueño: backend/modulos/auditoria. Los demás módulos escriben por su API, en su propia transacción.
-- Igual a docs/diseno/esquema.sql; acciones en docs/diseno/acceso-y-empresas.md §5.

CREATE SCHEMA auditoria;

CREATE TYPE auditoria.actor AS ENUM ('usuario', 'sistema');

CREATE TABLE auditoria.registro (
  id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id   bigint REFERENCES empresas.empresa (id),      -- NULL: acción de plataforma o de acceso
  ocurrido_en  timestamptz NOT NULL DEFAULT now(),
  actor        auditoria.actor NOT NULL,
  usuario_id   bigint REFERENCES identidad.usuario (id),
  modulo       text NOT NULL CHECK (modulo ~ '^[a-z_]{2,30}$'),
  accion       text NOT NULL CHECK (accion ~ '^[a-z_]+\.[a-z_]+$'),   -- p. ej., miembro.permisos_cambiados
  entidad      text NOT NULL CHECK (length(entidad) BETWEEN 1 AND 40),
  entidad_id   text NOT NULL CHECK (length(entidad_id) BETWEEN 1 AND 60),
  antes        jsonb,
  despues      jsonb,                          -- sin contraseñas, tokens ni datos personales de clientes
  ip           inet,
  CONSTRAINT registro_actor_ck CHECK ((actor = 'usuario') = (usuario_id IS NOT NULL))
);
CREATE INDEX registro_empresa_idx ON auditoria.registro (empresa_id, ocurrido_en DESC, id DESC);
CREATE INDEX registro_entidad_idx ON auditoria.registro (empresa_id, entidad, entidad_id, ocurrido_en DESC);
CREATE INDEX registro_tiempo_brin ON auditoria.registro USING brin (ocurrido_en);

CREATE FUNCTION auditoria.impedir_cambios() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'auditoria.registro es de solo inserción';
END $$;

CREATE TRIGGER registro_solo_insercion BEFORE UPDATE OR DELETE OR TRUNCATE ON auditoria.registro
  FOR EACH STATEMENT EXECUTE FUNCTION auditoria.impedir_cambios();

-- Una empresa ve lo suyo; la plataforma (superadministración) ve todo, también lo que no es de una
-- empresa (accesos). Se puede insertar sin empresa desde los flujos de acceso.
ALTER TABLE auditoria.registro ENABLE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON auditoria.registro
  USING (empresa_id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()))
  WITH CHECK (empresa_id IS NULL OR empresa_id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()));
