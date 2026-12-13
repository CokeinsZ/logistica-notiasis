-- Módulo `envios` · catálogo compartido de transportadoras.
-- Dueño: backend/modulos/envios. Solo este módulo escribe en el esquema `envios`.
-- Compartido por todas las empresas (sin empresa_id ni RLS); lo mantiene la plataforma.
-- Igual a docs/diseno/esquema.sql. Municipios, recomendaciones y oficinas llegan en la fase 3.

CREATE SCHEMA envios;

CREATE TABLE envios.transportadora (
  id              smallint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  nombre          text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 60),
  url_rastreo     text CHECK (url_rastreo ~ '^https://.+\{guia\}'),
  activa          boolean NOT NULL DEFAULT true,
  creado_en       timestamptz NOT NULL DEFAULT now(),
  actualizado_en  timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX transportadora_nombre_uk ON envios.transportadora (nucleo.normalizar(nombre));

-- Variantes con que llega el nombre de Dropi («INTER RAPIDISIMO», «ENVIA»…), normalizadas.
CREATE TABLE envios.alias_transportadora (
  alias              text PRIMARY KEY CHECK (alias = nucleo.normalizar(alias)),
  transportadora_id  smallint NOT NULL REFERENCES envios.transportadora (id)
);

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON envios.transportadora
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

-- Las transportadoras que usa hoy el sistema (legado/index.html, lista incluida y notas).
INSERT INTO envios.transportadora (nombre) VALUES
  ('TCC'), ('Envía'), ('Coordinadora'), ('Interrapidísimo'), ('Veloces'), ('Derocha Express');
