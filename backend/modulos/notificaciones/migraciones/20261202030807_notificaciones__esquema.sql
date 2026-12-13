-- Módulo `notificaciones` · avisos internos y cola de salida de mensajes (correo).
-- Dueño: backend/modulos/notificaciones. Igual a docs/diseno/esquema.sql (las plantillas de
-- WhatsApp y su uso llegan en la fase 5, con los pedidos). Reglas en acceso-y-empresas.md §6.

CREATE SCHEMA notificaciones;

CREATE TYPE notificaciones.tipo_aviso     AS ENUM ('miembro_pendiente', 'empresa_pendiente', 'sincronizacion_fallida',
                                                   'marca_sin_reflejar', 'programados_hoy', 'token_por_vencer',
                                                   'solicitud_titular', 'general');
CREATE TYPE notificaciones.canal          AS ENUM ('correo', 'whatsapp');
CREATE TYPE notificaciones.estado_mensaje AS ENUM ('pendiente', 'enviado', 'entregado', 'leido', 'fallido', 'descartado');

-- Avisos para una persona (una fila por destinatario). empresa_id NULL: avisos de plataforma.
CREATE TABLE notificaciones.aviso (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id  bigint REFERENCES empresas.empresa (id),
  usuario_id  bigint NOT NULL REFERENCES identidad.usuario (id),
  tipo        notificaciones.tipo_aviso NOT NULL,
  titulo      text NOT NULL CHECK (length(btrim(titulo)) BETWEEN 2 AND 120),
  detalle     text CHECK (length(detalle) <= 1000),
  enlace      text CHECK (enlace ~ '^/'),
  clave       text,
  creado_en   timestamptz NOT NULL DEFAULT now(),
  leido_en    timestamptz,
  CONSTRAINT aviso_clave_uk UNIQUE (usuario_id, clave)
);
CREATE INDEX aviso_no_leido_idx ON notificaciones.aviso (usuario_id, creado_en DESC) WHERE leido_en IS NULL;
CREATE INDEX aviso_leido_idx    ON notificaciones.aviso (leido_en) WHERE leido_en IS NOT NULL;

-- Cola de salida (correo; WhatsApp Cloud API en la entrega 3). empresa_id NULL: correos de acceso.
CREATE TABLE notificaciones.mensaje (
  id                  bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id          bigint REFERENCES empresas.empresa (id),
  canal               notificaciones.canal NOT NULL,
  destino             text NOT NULL CHECK (length(destino) BETWEEN 5 AND 200),
  asunto              text CHECK (length(asunto) <= 200),
  cuerpo              text CHECK (length(cuerpo) <= 4000),
  estado              notificaciones.estado_mensaje NOT NULL DEFAULT 'pendiente',
  intentos            smallint NOT NULL DEFAULT 0 CHECK (intentos >= 0),
  proximo_intento_en  timestamptz NOT NULL DEFAULT now(),
  ultimo_error        text CHECK (length(ultimo_error) <= 2000),
  creado_en           timestamptz NOT NULL DEFAULT now(),
  enviado_en          timestamptz,
  actualizado_en      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX mensaje_pendiente_idx ON notificaciones.mensaje (proximo_intento_en) WHERE estado = 'pendiente';

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON notificaciones.mensaje
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

-- Cada persona ve y marca sus avisos; los crea una acción de su empresa o la plataforma; solo la
-- plataforma (mantenimiento) los borra.
ALTER TABLE notificaciones.aviso ENABLE ROW LEVEL SECURITY;
CREATE POLICY propios ON notificaciones.aviso FOR SELECT
  USING (usuario_id = (SELECT nucleo.usuario_actual()) OR (SELECT nucleo.es_plataforma()));
CREATE POLICY leer ON notificaciones.aviso FOR UPDATE
  USING (usuario_id = (SELECT nucleo.usuario_actual()) OR (SELECT nucleo.es_plataforma()));
CREATE POLICY crear ON notificaciones.aviso FOR INSERT
  WITH CHECK (empresa_id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()));
CREATE POLICY limpiar ON notificaciones.aviso FOR DELETE
  USING ((SELECT nucleo.es_plataforma()));

-- Los mensajes los encola una acción (de una empresa o de acceso) y los envía el worker.
ALTER TABLE notificaciones.mensaje ENABLE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON notificaciones.mensaje
  USING (empresa_id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()))
  WITH CHECK (empresa_id IS NULL OR empresa_id = (SELECT nucleo.empresa_actual()) OR (SELECT nucleo.es_plataforma()));
