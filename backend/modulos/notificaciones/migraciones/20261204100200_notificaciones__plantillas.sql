-- Módulo `notificaciones` · plantillas de WhatsApp de cada empresa (NOT-01 a NOT-03): mensajes con variables
-- que se rellenan con los datos del pedido. `para_aviso` y `con_anticipo` reemplazan las palabras «aviso 1» y
-- «anticipo» que el sistema anterior buscaba en el nombre. `version`: concurrencia optimista. Igual a
-- docs/diseno/esquema.sql (el uso de las plantillas, NOT-08, llega en la entrega 3).

CREATE TYPE notificaciones.contexto AS ENUM ('confirmacion', 'novedad', 'oficina', 'general');

CREATE TABLE notificaciones.plantilla (
  id               bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id       bigint NOT NULL REFERENCES empresas.empresa (id),
  nombre           text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 60),
  contexto         notificaciones.contexto NOT NULL DEFAULT 'confirmacion',
  para_aviso       smallint CHECK (para_aviso IN (1, 2)),
  con_anticipo     boolean,
  filtro_producto  text CHECK (length(filtro_producto) <= 80),
  mensaje          text NOT NULL CHECK (length(btrim(mensaje)) BETWEEN 1 AND 1500),
  activa           boolean NOT NULL DEFAULT true,
  orden            smallint NOT NULL DEFAULT 0,
  version          integer NOT NULL DEFAULT 1,
  creado_en        timestamptz NOT NULL DEFAULT now(),
  actualizado_en   timestamptz NOT NULL DEFAULT now(),
  actualizado_por  bigint,
  CONSTRAINT plantilla_empresa_uk  UNIQUE (empresa_id, id),
  CONSTRAINT plantilla_autor_fk    FOREIGN KEY (empresa_id, actualizado_por) REFERENCES empresas.miembro (empresa_id, usuario_id)
);
CREATE UNIQUE INDEX plantilla_nombre_uk ON notificaciones.plantilla (empresa_id, nucleo.normalizar(nombre));

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON notificaciones.plantilla
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

CALL nucleo.aislar_por_empresa('notificaciones.plantilla');
