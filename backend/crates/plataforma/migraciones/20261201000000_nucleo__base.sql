-- Base compartida: extensiones, esquema `nucleo` y el contexto de cada transacción para el
-- aislamiento por empresa (seguridad por filas). Dueño: backend/crates/plataforma.
-- Se aplica antes que cualquier módulo. Diseño: docs/diseno/esquema.sql y base-de-datos.md §3.

-- ---------------------------------------------------------------------
-- Extensiones
-- ---------------------------------------------------------------------
CREATE EXTENSION IF NOT EXISTS btree_gist;  -- vigencias sin solapes (precios)
CREATE EXTENSION IF NOT EXISTS citext;      -- usuarios y correos sin distinguir mayúsculas
CREATE EXTENSION IF NOT EXISTS pg_trgm;     -- búsqueda por partes
CREATE EXTENSION IF NOT EXISTS unaccent;    -- búsqueda sin tildes

CREATE SCHEMA nucleo;

CREATE DOMAIN nucleo.dinero   AS bigint  CHECK (VALUE >= 0);                -- pesos colombianos, sin decimales
CREATE DOMAIN nucleo.conteo   AS integer CHECK (VALUE >= 0);
CREATE DOMAIN nucleo.telefono AS text    CHECK (VALUE ~ '^[0-9]{7,10}$');   -- solo dígitos, los últimos 10
CREATE DOMAIN nucleo.correo   AS citext  CHECK (VALUE ~ '^[^@\s]+@[^@\s]+\.[^@\s]{2,}$');

-- Minúsculas, sin tildes y con espacios simples: claves únicas y búsquedas (antes sinTilde_).
-- IMMUTABLE para poder indexarla.
CREATE FUNCTION nucleo.normalizar(texto text) RETURNS text
  LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT
  RETURN lower(regexp_replace(btrim(public.unaccent('public.unaccent'::regdictionary, texto)), '\s+', ' ', 'g'));

CREATE FUNCTION nucleo.tocar_actualizado_en() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  NEW.actualizado_en := now();
  RETURN NEW;
END $$;

-- ---------------------------------------------------------------------
-- Contexto de la transacción. Lo fija la unidad de trabajo de la aplicación con
-- set_config(…, true) (equivale a SET LOCAL: vale solo hasta el fin de la transacción).
-- ---------------------------------------------------------------------
CREATE FUNCTION nucleo.empresa_actual() RETURNS bigint
  LANGUAGE sql STABLE PARALLEL SAFE
  RETURN nullif(current_setting('vj.empresa_id', true), '')::bigint;

CREATE FUNCTION nucleo.usuario_actual() RETURNS bigint
  LANGUAGE sql STABLE PARALLEL SAFE
  RETURN nullif(current_setting('vj.usuario_id', true), '')::bigint;

CREATE FUNCTION nucleo.es_plataforma() RETURNS boolean
  LANGUAGE sql STABLE PARALLEL SAFE
  RETURN coalesce(current_setting('vj.plataforma', true), '') = 'on';

-- Aislamiento estándar de una tabla con empresa_id: el rol de la aplicación solo ve y escribe
-- las filas de la empresa de la transacción (o todas, en modo plataforma). Cada migración que
-- crea una tabla de empresa termina con CALL nucleo.aislar_por_empresa('<esquema>.<tabla>').
CREATE PROCEDURE nucleo.aislar_por_empresa(tabla regclass)
  LANGUAGE plpgsql AS $$
BEGIN
  EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', tabla);
  EXECUTE format($p$CREATE POLICY por_empresa ON %s
    USING (empresa_id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()))
    WITH CHECK (empresa_id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()))$p$, tabla);
END $$;

-- Permisos del rol de la aplicación (vj_app): solo datos, sin DDL, sujeto a la seguridad por
-- filas. Lo llama `vj migrar` después de aplicar todas las migraciones; es idempotente. Recorre
-- los esquemas del dueño de la base, así cada módulo nuevo queda cubierto sin tocar esto.
CREATE PROCEDURE nucleo.otorgar_permisos_app()
  LANGUAGE plpgsql AS $$
DECLARE esquema name;
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'vj_app') THEN
    RAISE NOTICE 'El rol vj_app no existe: no se otorgan permisos.';
    RETURN;
  END IF;
  FOR esquema IN
    SELECT n.nspname FROM pg_namespace n
    WHERE n.nspowner = (SELECT r.oid FROM pg_roles r WHERE r.rolname = current_user)
      AND n.nspname <> 'public' AND n.nspname <> 'information_schema' AND n.nspname NOT LIKE 'pg\_%'
  LOOP
    EXECUTE format('GRANT USAGE ON SCHEMA %I TO vj_app', esquema);
    EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA %I TO vj_app', esquema);
    EXECUTE format('GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA %I TO vj_app', esquema);
  END LOOP;
  -- La auditoría solo crece (fase 2).
  IF to_regclass('auditoria.registro') IS NOT NULL THEN
    REVOKE UPDATE, DELETE, TRUNCATE ON auditoria.registro FROM vj_app;
  END IF;
END $$;

REVOKE EXECUTE ON PROCEDURE nucleo.aislar_por_empresa(regclass) FROM PUBLIC;
REVOKE EXECUTE ON PROCEDURE nucleo.otorgar_permisos_app() FROM PUBLIC;
