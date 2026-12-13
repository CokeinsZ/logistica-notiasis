-- Módulo `trabajos` · cola de tareas en segundo plano (el worker la consume en modo plataforma).
-- Dueño: backend/modulos/trabajos. Igual a docs/diseno/esquema.sql; reglas en
-- docs/diseno/acceso-y-empresas.md §7.

CREATE SCHEMA trabajos;

CREATE TYPE trabajos.estado AS ENUM ('pendiente', 'en_proceso', 'completado', 'fallido');

CREATE TABLE trabajos.trabajo (
  id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id      bigint REFERENCES empresas.empresa (id),   -- NULL: tarea de plataforma (mantenimiento)
  tipo            text NOT NULL CHECK (tipo ~ '^[a-z_]+\.[a-z_]+$'),   -- p. ej., dropi.sincronizar
  carga           jsonb NOT NULL DEFAULT '{}',
  prioridad       smallint NOT NULL DEFAULT 100,   -- menor sale antes: lo que pide una persona va primero
  estado          trabajos.estado NOT NULL DEFAULT 'pendiente',
  ejecutar_en     timestamptz NOT NULL DEFAULT now(),
  intentos        smallint NOT NULL DEFAULT 0 CHECK (intentos >= 0),
  max_intentos    smallint NOT NULL DEFAULT 5 CHECK (max_intentos >= 1),
  tomado_en       timestamptz,
  tomado_por      text,
  ultimo_error    text CHECK (length(ultimo_error) <= 2000),
  clave_unica     text,     -- idempotencia: p. ej., un corte por empresa y hora programada
  clave_activa    text,     -- a lo sumo un trabajo pendiente o en proceso con esta clave
  solicitado_por  bigint REFERENCES identidad.usuario (id),
  creado_en       timestamptz NOT NULL DEFAULT now(),
  terminado_en    timestamptz,
  CONSTRAINT trabajo_clave_uk UNIQUE (clave_unica),
  CONSTRAINT trabajo_fin_ck   CHECK ((estado IN ('completado', 'fallido')) = (terminado_en IS NOT NULL))
);
CREATE UNIQUE INDEX trabajo_activo_uk  ON trabajos.trabajo (clave_activa) WHERE estado IN ('pendiente', 'en_proceso');
CREATE INDEX trabajo_listo_idx         ON trabajos.trabajo (prioridad, ejecutar_en) WHERE estado = 'pendiente';
CREATE INDEX trabajo_en_proceso_idx    ON trabajos.trabajo (tomado_en) WHERE estado = 'en_proceso';
CREATE INDEX trabajo_terminado_idx     ON trabajos.trabajo (terminado_en) WHERE terminado_en IS NOT NULL;
CALL nucleo.aislar_por_empresa('trabajos.trabajo');
