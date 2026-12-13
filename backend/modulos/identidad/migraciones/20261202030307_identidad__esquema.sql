-- Módulo `identidad` · cuentas globales, sesiones y enlaces de acceso.
-- Dueño: backend/modulos/identidad. Solo este módulo escribe en el esquema `identidad`.
-- Sin RLS: una cuenta es global (puede trabajar en varias empresas); los demás módulos conocen a
-- las personas por empresas.miembro. Igual a docs/diseno/esquema.sql.
-- Reglas: docs/diseno/acceso-y-empresas.md §1 y §2.

CREATE SCHEMA identidad;

CREATE TYPE identidad.estado_cuenta   AS ENUM ('activa', 'bloqueada');    -- bloqueo en toda la plataforma
CREATE TYPE identidad.proposito_token AS ENUM ('activacion', 'recuperacion');

CREATE TABLE identidad.usuario (
  id                    bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  usuario               citext NOT NULL,              -- con lo que entra: nombre de usuario o correo
  nombre                text NOT NULL,                -- nombre de la persona (cada empresa le pone su nombre visible)
  correo                nucleo.correo,                -- opcional: recuperar la contraseña por correo
  hash_contrasena       text,                         -- Argon2id; NULL hasta activar la cuenta
  estado                identidad.estado_cuenta NOT NULL DEFAULT 'activa',
  es_superadministrador boolean NOT NULL DEFAULT false,
  totp_cifrado          bytea,                        -- segundo factor (entrega 3)
  intentos_fallidos     smallint NOT NULL DEFAULT 0 CHECK (intentos_fallidos >= 0),
  bloqueado_hasta       timestamptz,
  ultimo_acceso_en      timestamptz,
  creado_en             timestamptz NOT NULL DEFAULT now(),
  actualizado_en        timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT usuario_usuario_uk  UNIQUE (usuario),
  CONSTRAINT usuario_correo_uk   UNIQUE (correo),
  CONSTRAINT usuario_usuario_ck  CHECK (usuario::text ~ '^[a-z0-9._-]{3,30}$'
                                        OR usuario::text ~ '^[^@\sA-Z]+@[^@\sA-Z]+\.[^@\sA-Z]{2,}$'),
  CONSTRAINT usuario_nombre_ck   CHECK (length(btrim(nombre)) BETWEEN 2 AND 80)
);

-- Sesiones en el servidor: solo la huella (SHA-256) del token que va en la cookie.
CREATE TABLE identidad.sesion (
  id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  usuario_id      bigint NOT NULL REFERENCES identidad.usuario (id),
  token_hash      bytea NOT NULL CHECK (octet_length(token_hash) = 32),
  recordarme      boolean NOT NULL DEFAULT false,
  creada_en       timestamptz NOT NULL DEFAULT now(),
  ultimo_uso_en   timestamptz NOT NULL DEFAULT now(),
  expira_en       timestamptz NOT NULL,
  revocada_en     timestamptz,
  ip              inet,
  agente_usuario  text CHECK (length(agente_usuario) <= 300),
  CONSTRAINT sesion_token_uk     UNIQUE (token_hash),
  CONSTRAINT sesion_vigencia_ck  CHECK (expira_en > creada_en)
);
CREATE INDEX sesion_usuario_vigente_idx ON identidad.sesion (usuario_id) WHERE revocada_en IS NULL;
CREATE INDEX sesion_expira_idx          ON identidad.sesion (expira_en);

-- Enlaces de un solo uso: activar la cuenta (definir la contraseña) o restablecerla.
CREATE TABLE identidad.token_usuario (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  usuario_id  bigint NOT NULL REFERENCES identidad.usuario (id),
  proposito   identidad.proposito_token NOT NULL,
  token_hash  bytea NOT NULL CHECK (octet_length(token_hash) = 32),
  creado_por  bigint REFERENCES identidad.usuario (id),       -- NULL: lo pidió el propio usuario
  creado_en   timestamptz NOT NULL DEFAULT now(),
  expira_en   timestamptz NOT NULL,
  usado_en    timestamptz,
  CONSTRAINT token_usuario_token_uk     UNIQUE (token_hash),
  CONSTRAINT token_usuario_vigencia_ck  CHECK (expira_en > creado_en)
);
CREATE INDEX token_usuario_vigente_idx ON identidad.token_usuario (usuario_id, proposito) WHERE usado_en IS NULL;
CREATE INDEX token_usuario_expira_idx  ON identidad.token_usuario (expira_en);

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON identidad.usuario
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();
