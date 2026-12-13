-- El proyecto pasó a llamarse Logistica Notiasis (13/12/2026). Las variables de la transacción
-- usan ahora el prefijo `notiasis.`, y el rol de la aplicación se llama `notiasis_app`. Las
-- migraciones ya aplicadas no se editan: aquí se reemplazan las funciones que leían `vj.*` y el
-- procedimiento que otorgaba los permisos a `vj_app`. Las políticas siguen llamando a las mismas
-- funciones, así que no hay que tocarlas.
-- En una base que ya existía, los roles y la base se renombran antes de desplegar con
-- infra/renombrar-base-a-notiasis.sh (docs/despliegue.md).

CREATE OR REPLACE FUNCTION nucleo.empresa_actual() RETURNS bigint
  LANGUAGE sql STABLE PARALLEL SAFE
  RETURN nullif(current_setting('notiasis.empresa_id', true), '')::bigint;

CREATE OR REPLACE FUNCTION nucleo.usuario_actual() RETURNS bigint
  LANGUAGE sql STABLE PARALLEL SAFE
  RETURN nullif(current_setting('notiasis.usuario_id', true), '')::bigint;

CREATE OR REPLACE FUNCTION nucleo.es_plataforma() RETURNS boolean
  LANGUAGE sql STABLE PARALLEL SAFE
  RETURN coalesce(current_setting('notiasis.plataforma', true), '') = 'on';

-- Permisos del rol de la aplicación (notiasis_app): solo datos, sin DDL, sujeto a la seguridad por
-- filas. Lo llama `notiasis migrar` después de aplicar todas las migraciones; es idempotente.
-- Recorre los esquemas del dueño de la base, así cada módulo nuevo queda cubierto sin tocar esto.
CREATE OR REPLACE PROCEDURE nucleo.otorgar_permisos_app()
  LANGUAGE plpgsql AS $$
DECLARE esquema name;
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'notiasis_app') THEN
    RAISE NOTICE 'El rol notiasis_app no existe: no se otorgan permisos.';
    RETURN;
  END IF;
  FOR esquema IN
    SELECT n.nspname FROM pg_namespace n
    WHERE n.nspowner = (SELECT r.oid FROM pg_roles r WHERE r.rolname = current_user)
      AND n.nspname <> 'public' AND n.nspname <> 'information_schema' AND n.nspname NOT LIKE 'pg\_%'
  LOOP
    EXECUTE format('GRANT USAGE ON SCHEMA %I TO notiasis_app', esquema);
    EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA %I TO notiasis_app', esquema);
    EXECUTE format('GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA %I TO notiasis_app', esquema);
  END LOOP;
  -- La auditoría solo crece (fase 2).
  IF to_regclass('auditoria.registro') IS NOT NULL THEN
    REVOKE UPDATE, DELETE, TRUNCATE ON auditoria.registro FROM notiasis_app;
  END IF;
END $$;

REVOKE EXECUTE ON PROCEDURE nucleo.otorgar_permisos_app() FROM PUBLIC;
