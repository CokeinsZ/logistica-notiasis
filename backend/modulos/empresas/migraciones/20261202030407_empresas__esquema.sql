-- Módulo `empresas` · empresas (tenants), miembros, permisos, perfiles e invitaciones.
-- Dueño: backend/modulos/empresas. Solo este módulo escribe en el esquema `empresas`.
-- Igual a docs/diseno/esquema.sql; reglas en docs/diseno/acceso-y-empresas.md §3 y §4.

CREATE SCHEMA empresas;

CREATE TYPE empresas.estado_empresa  AS ENUM ('pendiente', 'activa', 'suspendida', 'cerrada');
CREATE TYPE empresas.rol             AS ENUM ('administrador', 'operador');
-- retirado: la persona salió de la empresa (EMP-18). La fila se conserva porque la historia
-- (aprobaciones, invitaciones y, desde la fase 5, gestiones) la referencia.
CREATE TYPE empresas.estado_miembro  AS ENUM ('pendiente', 'activo', 'bloqueado', 'retirado');
CREATE TYPE empresas.tipo_invitacion AS ENUM ('personal', 'abierta');
CREATE TYPE empresas.permiso AS ENUM (
  'gestionar_pedidos',     -- Mi día, gestiones y notas                     (antes gestionar_pedidos)
  'ver_pedidos',           -- tablero y listas de pedidos                    (antes ver_dropi)
  'ver_clientes',          -- nombre, celular y dirección completos          (antes ver_clientes)
  'ver_valores',           -- montos en tablero, listas y exportaciones      (antes ver_valores)
  'exportar',              -- descargar listas                               (nuevo)
  'editar_envios',         -- transportadoras y oficinas                     (antes editar_envios)
  'borrar_notas',          -- borrar notas de la bitácora                    (antes borrar)
  'gestionar_productos',   -- productos, precios y proveedores               (antes solo administrador)
  'ver_desempeno',         -- desempeño del equipo y cortes                  (antes solo administrador)
  'gestionar_seguimiento'  -- novedades y pedidos en oficina                 (nuevo, entrega 2)
);

CREATE TABLE empresas.empresa (
  id                 bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  nombre             text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 80),
  nit                text CHECK (nit ~ '^[0-9]{6,12}(-[0-9])?$'),   -- opcional (persona natural)
  estado             empresas.estado_empresa NOT NULL DEFAULT 'pendiente',
  aprobada_por       bigint REFERENCES identidad.usuario (id),       -- superadministrador
  aprobada_en        timestamptz,
  suspendida_en      timestamptz,
  motivo_suspension  text CHECK (length(motivo_suspension) <= 500),
  creado_en          timestamptz NOT NULL DEFAULT now(),
  actualizado_en     timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT empresa_aprobacion_ck  CHECK ((aprobada_por IS NULL) = (aprobada_en IS NULL)),
  CONSTRAINT empresa_suspension_ck  CHECK ((estado = 'suspendida') = (suspendida_en IS NOT NULL))
);
CREATE UNIQUE INDEX empresa_nombre_uk ON empresas.empresa (nucleo.normalizar(nombre));
CREATE UNIQUE INDEX empresa_nit_uk    ON empresas.empresa (nit) WHERE nit IS NOT NULL;
CREATE INDEX empresa_pendiente_idx    ON empresas.empresa (creado_en) WHERE estado = 'pendiente';

-- Pertenencia de una cuenta a una empresa (antes, la pestaña Usuarios).
CREATE TABLE empresas.miembro (
  empresa_id        bigint NOT NULL REFERENCES empresas.empresa (id),
  usuario_id        bigint NOT NULL REFERENCES identidad.usuario (id),
  nombre_visible    text NOT NULL CHECK (length(btrim(nombre_visible)) BETWEEN 2 AND 60),
  rol               empresas.rol NOT NULL DEFAULT 'operador',
  estado            empresas.estado_miembro NOT NULL DEFAULT 'pendiente',
  es_propietario    boolean NOT NULL DEFAULT false,      -- reemplaza a ADMIN_EMAIL, uno por empresa
  invitado_por      bigint,                              -- quién lo invitó (enlaces de acceso, IDN-07)
  aprobado_por      bigint,
  aprobado_en       timestamptz,
  ultimo_acceso_en  timestamptz,
  creado_en         timestamptz NOT NULL DEFAULT now(),
  actualizado_en    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (empresa_id, usuario_id),
  CONSTRAINT miembro_aprobador_fk    FOREIGN KEY (empresa_id, aprobado_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT miembro_invitador_fk    FOREIGN KEY (empresa_id, invitado_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT miembro_propietario_ck  CHECK (NOT es_propietario OR (rol = 'administrador' AND estado = 'activo')),
  CONSTRAINT miembro_aprobacion_ck   CHECK ((aprobado_por IS NULL) = (aprobado_en IS NULL))
);
-- Dos personas no pueden verse igual en las métricas de una empresa (antes todo era por nombre).
CREATE UNIQUE INDEX miembro_nombre_uk          ON empresas.miembro (empresa_id, nucleo.normalizar(nombre_visible));
CREATE UNIQUE INDEX miembro_un_propietario_uk  ON empresas.miembro (empresa_id) WHERE es_propietario;
CREATE INDEX miembro_usuario_idx               ON empresas.miembro (usuario_id);
CREATE INDEX miembro_pendiente_idx             ON empresas.miembro (empresa_id, creado_en) WHERE estado = 'pendiente';

CREATE TABLE empresas.miembro_permiso (
  empresa_id    bigint NOT NULL,
  usuario_id    bigint NOT NULL,
  permiso       empresas.permiso NOT NULL,
  otorgado_por  bigint,
  otorgado_en   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (empresa_id, usuario_id, permiso),
  CONSTRAINT miembro_permiso_miembro_fk   FOREIGN KEY (empresa_id, usuario_id) REFERENCES empresas.miembro (empresa_id, usuario_id) ON DELETE CASCADE,
  CONSTRAINT miembro_permiso_otorgante_fk FOREIGN KEY (empresa_id, otorgado_por) REFERENCES empresas.miembro (empresa_id, usuario_id)
);

-- Plantillas de permisos de cada empresa («Aplicar perfil confirmador»).
CREATE TABLE empresas.perfil (
  id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id      bigint NOT NULL REFERENCES empresas.empresa (id),
  nombre          text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 40),
  descripcion     text CHECK (length(descripcion) <= 300),
  permisos        empresas.permiso[] NOT NULL DEFAULT '{}',
  creado_en       timestamptz NOT NULL DEFAULT now(),
  actualizado_en  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT perfil_empresa_uk UNIQUE (empresa_id, id)
);
CREATE UNIQUE INDEX perfil_nombre_uk ON empresas.perfil (empresa_id, nucleo.normalizar(nombre));

-- Invitaciones: «personal» (una persona, un uso, entra aprobada) o «abierta» (enlace reutilizable;
-- quien lo usa queda pendiente de aprobación, como el «Registrarme» de hoy).
CREATE TABLE empresas.invitacion (
  id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id   bigint NOT NULL REFERENCES empresas.empresa (id),
  tipo         empresas.tipo_invitacion NOT NULL,
  token_hash   bytea NOT NULL CHECK (octet_length(token_hash) = 32),
  rol          empresas.rol NOT NULL DEFAULT 'operador',
  perfil_id    bigint,
  nombre_sugerido text CHECK (length(btrim(nombre_sugerido)) BETWEEN 2 AND 60),   -- personal: a quién va
  usos         nucleo.conteo NOT NULL DEFAULT 0,
  creada_por   bigint NOT NULL,
  creada_en    timestamptz NOT NULL DEFAULT now(),
  expira_en    timestamptz NOT NULL,
  revocada_en  timestamptz,
  CONSTRAINT invitacion_token_uk     UNIQUE (token_hash),
  CONSTRAINT invitacion_perfil_fk    FOREIGN KEY (empresa_id, perfil_id) REFERENCES empresas.perfil (empresa_id, id) ON DELETE SET NULL (perfil_id),
  CONSTRAINT invitacion_autor_fk     FOREIGN KEY (empresa_id, creada_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT invitacion_vigencia_ck  CHECK (expira_en > creada_en),
  CONSTRAINT invitacion_un_uso_ck    CHECK (tipo = 'abierta' OR usos <= 1)
);
-- Un solo enlace abierto vigente por empresa (crear uno nuevo revoca el anterior).
CREATE UNIQUE INDEX invitacion_abierta_vigente_uk ON empresas.invitacion (empresa_id)
  WHERE tipo = 'abierta' AND revocada_en IS NULL;

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON empresas.empresa
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();
CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON empresas.miembro
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();
CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON empresas.perfil
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

-- Perfiles iniciales de cada empresa (docs/diseno/acceso-y-empresas.md §3).
CREATE FUNCTION empresas.sembrar_perfiles() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO empresas.perfil (empresa_id, nombre, descripcion, permisos) VALUES
    (NEW.id, 'Confirmador', 'Mi día, pedidos, datos de clientes y envíos (el perfil confirmador de siempre).',
     '{gestionar_pedidos,ver_pedidos,ver_clientes,editar_envios}'),
    (NEW.id, 'Logística', 'Pedidos, datos de clientes, envíos, novedades y oficinas.',
     '{ver_pedidos,ver_clientes,editar_envios,gestionar_seguimiento}'),
    (NEW.id, 'Supervisor', 'Pedidos, clientes, valores, listas y desempeño del equipo.',
     '{ver_pedidos,ver_clientes,ver_valores,exportar,ver_desempeno}');
  RETURN NEW;
END $$;
CREATE TRIGGER sembrar_perfiles AFTER INSERT ON empresas.empresa
  FOR EACH ROW EXECUTE FUNCTION empresas.sembrar_perfiles();

-- Una persona ve las empresas donde es miembro (para elegir con cuál trabajar) y sus propias
-- membresías; dentro de una empresa ve a los demás miembros.
ALTER TABLE empresas.empresa ENABLE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON empresas.empresa
  USING (id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma())
         OR EXISTS (SELECT 1 FROM empresas.miembro m
                    WHERE m.empresa_id = empresa.id AND m.usuario_id = (SELECT nucleo.usuario_actual())))
  WITH CHECK (id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()));

ALTER TABLE empresas.miembro ENABLE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON empresas.miembro
  USING (empresa_id = (SELECT nucleo.empresa_actual()) OR usuario_id = (SELECT nucleo.usuario_actual())
         OR (SELECT nucleo.es_plataforma()))
  WITH CHECK (empresa_id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()));

CALL nucleo.aislar_por_empresa('empresas.miembro_permiso');
CALL nucleo.aislar_por_empresa('empresas.perfil');
CALL nucleo.aislar_por_empresa('empresas.invitacion');
