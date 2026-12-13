-- Módulo `pedidos` · pedidos de cada empresa, sus líneas, los estados de origen con su grupo y el historial
-- de cambios de grupo (PED-01 a PED-09). No conoce Dropi: `dropi` le entrega los pedidos ya traducidos.
-- Dueño: backend/modulos/pedidos. Solo este módulo escribe en el esquema `pedidos`. Igual a
-- docs/diseno/esquema.sql; con varios países (ADR 0014), los estados son de cada país y las fechas y la
-- moneda las pone quien registra, con la zona y la moneda de su cuenta.

CREATE SCHEMA pedidos;

CREATE TYPE pedidos.grupo_estado AS ENUM (
  'pendiente_confirmacion', 'cancelado', 'por_despachar', 'en_camino', 'en_oficina',
  'novedad', 'entregado', 'devolucion', 'indemnizado_perdido', 'sin_estado'
);
CREATE TYPE pedidos.origen AS ENUM ('dropi');

-- Cada cuenta de Dropi de una empresa es una fuente de pedidos (la crea `dropi` al conectar la cuenta).
CREATE TABLE pedidos.fuente (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  origen      pedidos.origen NOT NULL,
  nombre      text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 60),
  pais        text NOT NULL CHECK (pais ~ '^[A-Z]{2}$'),
  creado_en   timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT fuente_empresa_uk UNIQUE (empresa_id, id)
);
CREATE UNIQUE INDEX fuente_nombre_uk ON pedidos.fuente (empresa_id, origen, nucleo.normalizar(nombre));

-- Estados tal como los escribe el origen, por país, y su grupo (antes la pestaña Estados). Se registran
-- al llegar por primera vez con el grupo que sugieren las reglas (PED-02, PED-03); cada empresa puede
-- asignar otro (PED-04). `version`: concurrencia optimista.
CREATE TABLE pedidos.estado_externo (
  id                    bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id            bigint NOT NULL REFERENCES empresas.empresa (id),
  origen                pedidos.origen NOT NULL DEFAULT 'dropi',
  pais                  text NOT NULL CHECK (pais ~ '^[A-Z]{2}$'),
  nombre                text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 1 AND 120),
  grupo_sugerido        pedidos.grupo_estado NOT NULL,
  grupo_asignado        pedidos.grupo_estado,
  grupo                 pedidos.grupo_estado GENERATED ALWAYS AS (COALESCE(grupo_asignado, grupo_sugerido)) STORED,
  visto_primera_vez_en  timestamptz NOT NULL DEFAULT now(),
  actualizado_en        timestamptz NOT NULL DEFAULT now(),
  actualizado_por       bigint,
  version               integer NOT NULL DEFAULT 1,
  CONSTRAINT estado_empresa_uk  UNIQUE (empresa_id, id),
  CONSTRAINT estado_autor_fk    FOREIGN KEY (empresa_id, actualizado_por) REFERENCES empresas.miembro (empresa_id, usuario_id)
);
CREATE UNIQUE INDEX estado_externo_nombre_uk ON pedidos.estado_externo (empresa_id, origen, pais, nucleo.normalizar(nombre));

-- `fecha_creacion`: el día del pedido en la zona horaria de su cuenta (ADR 0014). `moneda` (ISO 4217) y los
-- montos en la unidad menor de esa moneda. `telefono` es el texto que llegó; el cliente se reconoce por el
-- celular con el prefijo de su país (`cliente_id`).
CREATE TABLE pedidos.pedido (
  id                     bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id             bigint NOT NULL REFERENCES empresas.empresa (id),
  fuente_id              bigint NOT NULL,
  id_externo             bigint NOT NULL,
  creado_en_origen       timestamptz NOT NULL,
  actualizado_en_origen  timestamptz,
  fecha_creacion         date NOT NULL,
  estado_externo_id      bigint NOT NULL,
  grupo                  pedidos.grupo_estado NOT NULL,
  cliente_id             bigint,
  nombre_cliente         text NOT NULL DEFAULT '' CHECK (length(nombre_cliente) <= 200),
  telefono               text NOT NULL DEFAULT '' CHECK (length(telefono) <= 40),
  telefono_digitos       text GENERATED ALWAYS AS (regexp_replace(telefono, '[^0-9]', '', 'g')) STORED,
  departamento           text NOT NULL DEFAULT '' CHECK (length(departamento) <= 80),
  ciudad                 text NOT NULL DEFAULT '' CHECK (length(ciudad) <= 120),
  municipio_id           integer REFERENCES envios.municipio (id),
  direccion              text NOT NULL DEFAULT '' CHECK (length(direccion) <= 500),
  transportadora         text NOT NULL DEFAULT '' CHECK (length(transportadora) <= 80),
  transportadora_id      smallint REFERENCES envios.transportadora (id),
  guia                   text CHECK (length(guia) <= 80),
  moneda                 text NOT NULL CHECK (moneda ~ '^[A-Z]{3}$'),
  total                  nucleo.dinero NOT NULL DEFAULT 0,
  flete                  nucleo.dinero NOT NULL DEFAULT 0,
  tienda                 text CHECK (length(tienda) <= 120),
  notas_origen           text CHECK (length(notas_origen) <= 1000),
  resumen_productos      text NOT NULL DEFAULT '' CHECK (length(resumen_productos) <= 600),
  unidades               nucleo.conteo NOT NULL DEFAULT 0,
  retirado_en            timestamptz,
  sincronizado_en        timestamptz NOT NULL DEFAULT now(),
  creado_en              timestamptz NOT NULL DEFAULT now(),
  actualizado_en         timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT pedido_externo_uk  UNIQUE (fuente_id, id_externo),
  CONSTRAINT pedido_empresa_uk  UNIQUE (empresa_id, id),
  CONSTRAINT pedido_fuente_fk   FOREIGN KEY (empresa_id, fuente_id) REFERENCES pedidos.fuente (empresa_id, id),
  CONSTRAINT pedido_estado_fk   FOREIGN KEY (empresa_id, estado_externo_id) REFERENCES pedidos.estado_externo (empresa_id, id),
  CONSTRAINT pedido_cliente_fk  FOREIGN KEY (empresa_id, cliente_id) REFERENCES clientes.cliente (empresa_id, id)
);
CREATE INDEX pedido_grupo_fecha_idx  ON pedidos.pedido (empresa_id, grupo, fecha_creacion) WHERE retirado_en IS NULL;
CREATE INDEX pedido_fecha_idx        ON pedidos.pedido (empresa_id, fecha_creacion) WHERE retirado_en IS NULL;
CREATE INDEX pedido_pendiente_idx    ON pedidos.pedido (empresa_id, creado_en_origen)
  WHERE grupo = 'pendiente_confirmacion' AND retirado_en IS NULL;
CREATE INDEX pedido_cliente_idx      ON pedidos.pedido (cliente_id, creado_en_origen DESC) WHERE cliente_id IS NOT NULL;
CREATE INDEX pedido_actualizado_idx  ON pedidos.pedido (empresa_id, actualizado_en_origen);
CREATE INDEX pedido_guia_idx         ON pedidos.pedido (empresa_id, guia) WHERE guia IS NOT NULL;
-- Para pasar los pedidos de un estado a su grupo nuevo (PED-04) y contarlos.
CREATE INDEX pedido_estado_idx       ON pedidos.pedido (empresa_id, estado_externo_id);
-- Los índices de trigramas no llevan empresa_id: las búsquedas son selectivas y la empresa se filtra
-- después (con empresa_id adelante, el planificador los usaba para filtrar la empresa y leía todo).
CREATE INDEX pedido_numero_trgm      ON pedidos.pedido USING gin ((id_externo::text) gin_trgm_ops);
CREATE INDEX pedido_telefono_trgm    ON pedidos.pedido USING gin (telefono_digitos gin_trgm_ops);
CREATE INDEX pedido_texto_trgm       ON pedidos.pedido USING gin
  (nucleo.normalizar(nombre_cliente || ' ' || resumen_productos || ' ' || ciudad || ' ' || coalesce(guia, '')) gin_trgm_ops);

-- Líneas del pedido. `producto_id`: el producto del catálogo de la empresa que le corresponde (por el ID de
-- Dropi o por el nombre), si lo hay (PED-08). Sin él, la línea sale en «productos sin catálogo» (PED-09).
CREATE TABLE pedidos.linea (
  empresa_id           bigint NOT NULL,
  pedido_id            bigint NOT NULL,
  posicion             smallint NOT NULL CHECK (posicion >= 1),
  producto_id_externo  bigint,
  nombre_producto      text NOT NULL CHECK (length(nombre_producto) <= 300),
  cantidad             nucleo.conteo NOT NULL,
  producto_id          bigint,
  PRIMARY KEY (pedido_id, posicion),
  CONSTRAINT linea_pedido_fk    FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos.pedido (empresa_id, id) ON DELETE CASCADE,
  CONSTRAINT linea_producto_fk  FOREIGN KEY (empresa_id, producto_id) REFERENCES productos.producto (empresa_id, id)
);
CREATE INDEX linea_producto_idx      ON pedidos.linea (producto_id) WHERE producto_id IS NOT NULL;
CREATE INDEX linea_sin_catalogo_idx  ON pedidos.linea (empresa_id, nucleo.normalizar(nombre_producto)) WHERE producto_id IS NULL;
CREATE INDEX linea_id_externo_idx    ON pedidos.linea (empresa_id, producto_id_externo) WHERE producto_id IS NULL;

-- Cada vez que un pedido cambia de grupo, con su hora (PED-05). `ocurrido_en`: la del origen si la trae;
-- si no, cuando se vio. `fecha`: ese día en la zona de la cuenta. `importado`: vino de otra fuente (el
-- historial del pedido en Dropi o la migración del Sheets), no de una sincronización.
CREATE TABLE pedidos.historial_estado (
  id                 bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id         bigint NOT NULL,
  pedido_id          bigint NOT NULL,
  estado_externo_id  bigint NOT NULL,
  grupo              pedidos.grupo_estado NOT NULL,
  grupo_anterior     pedidos.grupo_estado,
  ocurrido_en        timestamptz NOT NULL,
  observado_en       timestamptz NOT NULL DEFAULT now(),
  fecha              date NOT NULL,
  importado          boolean NOT NULL DEFAULT false,
  CONSTRAINT historial_empresa_uk  UNIQUE (empresa_id, id),
  CONSTRAINT historial_pedido_fk   FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos.pedido (empresa_id, id),
  CONSTRAINT historial_estado_fk   FOREIGN KEY (empresa_id, estado_externo_id) REFERENCES pedidos.estado_externo (empresa_id, id),
  CONSTRAINT historial_cambio_ck   CHECK (grupo_anterior IS DISTINCT FROM grupo)
);
CREATE INDEX historial_pedido_idx      ON pedidos.historial_estado (pedido_id, ocurrido_en);
CREATE INDEX historial_fecha_grupo_idx ON pedidos.historial_estado (empresa_id, fecha, grupo);

-- El grupo del pedido es siempre el de su estado (copia indexable). Corren con los permisos de quien
-- escribe, así que también respetan el aislamiento por empresa.
CREATE FUNCTION pedidos.copiar_grupo() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  SELECT e.grupo INTO NEW.grupo FROM pedidos.estado_externo e
  WHERE e.id = NEW.estado_externo_id AND e.empresa_id = NEW.empresa_id;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'el estado % no es de la empresa %', NEW.estado_externo_id, NEW.empresa_id
      USING ERRCODE = 'foreign_key_violation';
  END IF;
  RETURN NEW;
END $$;

CREATE TRIGGER pedido_copiar_grupo BEFORE INSERT OR UPDATE OF estado_externo_id ON pedidos.pedido
  FOR EACH ROW EXECUTE FUNCTION pedidos.copiar_grupo();

-- Al cambiar el grupo de un estado (PED-04), sus pedidos pasan al grupo nuevo. No es un cambio del pedido en
-- el origen: el historial no cambia.
CREATE FUNCTION pedidos.propagar_grupo() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  UPDATE pedidos.pedido SET grupo = NEW.grupo
  WHERE empresa_id = NEW.empresa_id AND estado_externo_id = NEW.id AND grupo IS DISTINCT FROM NEW.grupo;
  RETURN NULL;
END $$;

CREATE TRIGGER estado_propagar_grupo AFTER UPDATE OF grupo_asignado, grupo_sugerido ON pedidos.estado_externo
  FOR EACH ROW WHEN (OLD.grupo IS DISTINCT FROM NEW.grupo) EXECUTE FUNCTION pedidos.propagar_grupo();

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON pedidos.pedido
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();
CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON pedidos.estado_externo
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

CALL nucleo.aislar_por_empresa('pedidos.fuente');
CALL nucleo.aislar_por_empresa('pedidos.estado_externo');
CALL nucleo.aislar_por_empresa('pedidos.pedido');
CALL nucleo.aislar_por_empresa('pedidos.linea');
CALL nucleo.aislar_por_empresa('pedidos.historial_estado');

-- PED-07 · Búsqueda por número, celular, nombre, producto, ciudad o guía, dentro de la empresa de la
-- transacción. Con RLS, PostgreSQL no usa los índices de trigramas para LIKE (no es un operador
-- «leakproof») y leería toda la tabla. Esta función corre con los permisos del dueño (sin RLS) para poder
-- usar los índices, pero filtra siempre por nucleo.empresa_actual(), que fija la aplicación: no hay forma de
-- pedirle resultados de otra empresa. Devuelve IDs; los datos se leen después con RLS.
CREATE FUNCTION pedidos.buscar(p_texto text, p_limite integer DEFAULT 100) RETURNS SETOF bigint
  LANGUAGE plpgsql STABLE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
  empresa  bigint := nucleo.empresa_actual();
  texto    text   := nucleo.normalizar(coalesce(p_texto, ''));
  digitos  text   := regexp_replace(coalesce(p_texto, ''), '[^0-9]', '', 'g');
  patron   text;
BEGIN
  IF empresa IS NULL OR length(texto) < 3 THEN
    RETURN;
  END IF;
  patron := '%' || replace(replace(replace(texto, '\', '\\'), '%', '\%'), '_', '\_') || '%';
  RETURN QUERY EXECUTE format($q$
    SELECT id FROM (
      SELECT p.id, p.creado_en_origen FROM pedidos.pedido p
      WHERE p.empresa_id = %1$s AND p.retirado_en IS NULL
        AND nucleo.normalizar(p.nombre_cliente || ' ' || p.resumen_productos || ' ' || p.ciudad || ' ' || coalesce(p.guia, '')) LIKE %2$L
      UNION
      SELECT p.id, p.creado_en_origen FROM pedidos.pedido p
      WHERE %3$s AND p.empresa_id = %1$s AND p.retirado_en IS NULL AND p.id_externo::text LIKE %4$L
      UNION
      SELECT p.id, p.creado_en_origen FROM pedidos.pedido p
      WHERE %5$s AND p.empresa_id = %1$s AND p.retirado_en IS NULL AND p.telefono_digitos LIKE %4$L
    ) r ORDER BY creado_en_origen DESC LIMIT %6$s$q$,
    empresa, patron, CASE WHEN length(digitos) >= 3 THEN 'true' ELSE 'false' END, '%' || digitos || '%',
    CASE WHEN length(digitos) >= 4 THEN 'true' ELSE 'false' END,
    greatest(1, least(coalesce(p_limite, 100), 500)));
END $$;
